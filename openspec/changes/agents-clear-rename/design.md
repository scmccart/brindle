# Design

## Context

See proposal.md for why. Facts this design rests on, from `main` at a8ebf44e (2026-12-08):

- **Zone commands** (`agents-exit-command`): `src/agent/commands.rs` has `ZoneCommand { Exit }` with `ALL`, `name`, `long` (`brindle:exit`) and `description`; `CommandBy::Zone(..)` marks a completion row as Brindle's; `local_command` checks zone commands first (decision 3 of that change: Brindle's wins over an agent's command of the same name, whose row is hidden); `Local::{Zone(cmd), TakesNothing { command }}`; `ChatModel::submit` gives `Submit::Zone(cmd)`, enter on a fully typed row `KeyOutcome::Zone(cmd)`; `Agent` (`src/agent/mod.rs` ~1237) maps `ZoneCommand::Exit` to `AgentAsk::Close`, which `ZoneTreeView` turns into `request_close_zone`. That change's design said "every zone command takes nothing after its name today… the first command that takes one brings [an argument type]".
- **What the agents offer** (`remote-agent/tests/fixtures/acp/`, the latest captures): `rename` is offered by Claude (claude-agent-acp 0.112/0.113, Claude Code's own `/rename`), Codex (codex-acp 2.12.1/2.13, handled in the adapter by renaming the thread, with a `new name` hint) and Copilot (1.0.117+). No captured agent offers `clear`: claude-agent-acp hides Claude Code's built-in `/clear` (`HIDDEN_BUILT_IN_COMMANDS` in `src/claude-code-commands.ts`: "Starts a new Claude Code session… so the ACP session ID no longer names the conversation (#705). A client opens a new session instead."), but a typed `/clear` still reaches Claude Code. codex-acp has a `ThreadStartSource` of `clear` internally and no command.
- **Renaming today** (`agents-session-info` decision 8): `Workspace::rename_tab_at(tab)` opens the rename prompt; its submit sets the tab's manual title (`Tab::set_manual_title`) and, when there is one, calls `ZoneTreeView::retitle_active(title)` → `Agent::retitle` → `Requests::set_title` when `ChatModel::retitle` says the agent is ready, takes a title (`sessionCapabilities.title`, which Claude 0.112+ and Codex 2.12+ advertise; Copilot and Antigravity don't) and the title differs. A refusal is `Replied::TitleRefused` on the notice line. Captures show Claude and Codex take `session/set_title`, echo it in `session_info_update` and list the conversation under it.
- **Replacing a zone's agent** (`agents-session-list` decision 5): `ZoneTreeView::replace_agent(id, agent)` closes the old content (`CLOSE` → hang-up) and inserts the new `Agent` in the same zone, keeping profile, host, theme, font size and focus.
- **Starting in a known directory** (`agents-directory-picker`): `NewAgent::Chosen { profile, host, dir }` starts there or not at all. `AgentSpawnRequest.options` carries starting values (`agents-option-defaults`); `spawn::continuing` sends none.
- **Closing asks when busy**: `close::close_plan` (pure) → `ClosePlan::{Now, Ask(busy)}`; `Workspace` opens the confirmation for a `CloseTarget::{Zone, Tab}`, Cancel focused.

## Goals / Non-Goals

**Goals:**
- `/clear` and `/rename` are zone commands like `/exit`: the same precedence, long names, badge, dump marks, and the same "never a prompt" rule.
- `/rename` is the tab rename, not a second naming path: one place sets a manual title and tells the agent.
- `/clear` reuses `replace_agent` and the close confirmation: no new way to end or start a session.
- No server, wire, transcript, checkpoint, config or state-file change.

**Non-Goals:** reusing the running agent process for the new conversation (a second `session/new` on the same ACP connection; decision 3); `/new` or `/reset` aliases; `/clear` or `/rename` in a zone whose input is read-only (an exited or lost agent; as `/exit`, `agents-exit-command` question 3); renaming a listed conversation from the palette (`agents-air-session-management`'s `_session/rename`); a Brindle-only conversation title kept by the server for agents that can't take one.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `ZoneCommand::{Clear, Rename}`, `ZoneCommand::takes(self) -> Takes`, `ZoneRun`; `local_command`, `completion`, `completion_key` for them; the hint `<title>` | pure | `brindle`, `src/agent/commands.rs` |
| `Submit::Zone(ZoneRun)`, `KeyOutcome::Zone(ZoneRun)`, `Why::TakesNothing { command }` | GPUI-free model | `src/agent/model/{prompt, options}.rs` |
| `clear_request(profile, host, conversation, options) -> NewAgent` (the profile, host, directory and starting values a clear starts with) | pure | `src/agent/spawn.rs` |
| `ClosePlan` reused; `ConfirmFor::{Close, Clear}` on the confirmation's text | pure | `src/agent/close.rs` |
| `Agent` mapping `ZoneRun` to `AgentAsk::{Close, Clear, Rename(Option<String>)}` | shell (entity) | `src/agent/mod.rs` |
| `ZoneTreeView`: `request_clear_zone` (plan, ask or start the new agent and `replace_agent`); forwarding `Rename` to the window | shell (entity) | `src/zone_view.rs` |
| `Workspace`: `CloseTarget::Clear { tab, zone }`, `rename_zone_tab(tab, Some(title) | None)`, the notice | shell (entity) | `src/workspace.rs` |

No crate reference, dependency list or platform seam changes (`ports R1`, `R3`, `R4`). Every decision (what a submit is, what a clear starts, whether to ask) is a pure function with unit tests in its file (`fcis R1`–`R3`).

## Decisions

### 1. Zone commands may take text (`types R1`, `R2`, `R6`)

```rust
pub enum ZoneCommand { Exit, Clear, Rename }
pub enum Takes { Nothing, Line }            // ZoneCommand::takes
pub enum ZoneRun { Exit, Clear, Rename(Option<String>) }
pub enum Local { …, Zone(ZoneRun), TakesNothing { command: ZoneCommand } }
```

- `local_command` reads the command's line: for `Takes::Nothing` the rules stand (`/clear all` is `TakesNothing`, the text kept); for `Takes::Line` the rest of the line, trimmed, is the argument, `None` when blank. More lines after the command's line still make it a prompt.
- `ZoneRun` is what the model hands the entity, so an argument can only reach a command that takes one: `Exit` and `Clear` carry nothing, and no code path can give `/exit` a title (`types R6`).
- Completion lists `/clear` ("Start a new conversation in this zone") and `/rename` ("Rename this conversation", hint `<title>`). Enter on a fully typed `/clear` row runs it, as `/exit`; enter on `/rename` writes `/rename ` (it takes text), so the user types the title and enters again. A typed `/rename Build` then submits normally.
- *Rejected:* a `String` argument on every command (`/exit` would have to ignore one); parsing the title in the entity (a decision in the shell, `fcis R1`).

### 2. Precedence: Brindle's wins, as `/exit`'s does (`agents-exit-command` decision 3)

Claude, Codex and Copilot all offer `rename`; their rows are hidden, and `/rename` is Brindle's. Why: Brindle's rename names the tab and, for agents that take a title (Claude and Codex, the ones most used), sends `session/set_title`, which their adapters handle the same way their own `/rename` does (Codex's `/rename` and `set_title` both reach `renameSession`), without spending a turn; the agent's would rename its record but not the tab. Copilot, which offers `rename` and doesn't take a title, loses its own rename of its record: the tab is named, the Copilot list isn't (risk below; flag 2). No agent offers `clear`, and Claude's hidden one must never be sent (it breaks the ACP session's mapping), so Brindle's `/clear` also keeps a typed `/clear` from reaching Claude Code.

### 3. `/clear` starts a new agent in the zone (`fcis R1`, `process R13`)

- The entity emits `AgentAsk::Clear`. `ZoneTreeView::request_clear_zone(id)` asks `close_plan` for that zone alone: `Now` starts at once; `Ask(busy)` emits `ClearZoneAsk`, and `Workspace` opens the close confirmation with `CloseTarget::Clear { tab, zone }` (decision 4); its confirm calls back into `start_clear`.
- `start_clear` builds the request with `spawn::clear_request(profile, host, conversation, options)` (pure): the zone's profile (`continuing_profile`: refused with a notice when it is gone or no longer an agent profile), the zone's host, the conversation's `cwd` as `NewAgent::Chosen`'s `dir` (no directory palette: the zone already has one; a zone whose agent never got a conversation uses the directory it was started with), and the session's current option values as starting values (`OptionValue` per option id; values the profile's `options` name are overridden, others added). It makes the new `Agent` with `self.starts.agent(..)` and calls `replace_agent(id, agent)`, which closes the old session (`CLOSE`, the hang-up every close does) and keeps place, look and focus.
- **The old conversation** stays in the agent's own store, as after Close Zone, so it is listed under Agent Conversations… by an agent that lists. When the old session's agent advertised listing, `Workspace` shows a transient notice: "Started a new conversation. The earlier one is under Agent Conversations…". The draft, a queued prompt and a held prompt go with the old session, as on close.
- **The tab's manual title is cleared** when the zone is its tab's active zone (decision 6).
- *Rejected:* a second `session/new` on the running agent (fast, and the agent process is warm), because Brindle's session is one agent process with one ACP session and one log (`agent-sessions`' "The transcript names the agent's conversation"): a second conversation in the same server session would need a new wire message, a log cut or a new server session id for the same process, and checkpoint rules for both. Starting a new agent costs the agent's start (seconds for Claude) and shows the startup indicator, which the startup indicator already makes legible. A later change can make the server reuse the process behind the same `SPAWN_AGENT` (flag 1).
- *Rejected:* the profile's own starting values instead of the session's current ones: Claude Code's `/clear` keeps the model and permission mode, and so would a user who just switched to plan mode (flag 3).

### 4. A busy agent asks first

`/clear` while working or blocked would cancel the turn, so it asks as `/exit` does, with the same dialog and Cancel focused. The text differs: `ConfirmFor::Clear` gives "Clear the conversation?" and "Claude is working. Clearing stops it and starts a new conversation." (the busy lines as for a close), the confirm button "Clear". The draft is emptied before asking, as for `/exit`. This is the close confirmation with a different target, not a new dialog (`design R1`).

### 5. `/rename` is the tab rename (`fcis R9`)

- The entity emits `AgentAsk::Rename(title)`; `ZoneTreeView` forwards it as `ZoneEvent::RenameTab(title)` with its tab; `Workspace::rename_zone_tab(tab, title)`:
  - `Some(title)`: the submit path `rename_tab_at`'s prompt uses today, factored into `apply_tab_title(tab, text)`: `set_manual_title`, then `retitle_active`. The zone typing is the tab's active zone, so it is the one told.
  - `None`: `rename_tab_at(tab)`, the prompt opening with the tab's title.
- So `/rename` and Rename Tab can't disagree: the same rule decides whether the agent is told, and the same refusal shows on the notice line. An agent that can't take a title gets nothing, and the name lives in the tab's manual title, which the state file keeps (the Brindle-local fallback).
- It works during a turn: `set_title` doesn't wait for the turn (the server refuses only an unanswered earlier rename).
- *Rejected:* a Brindle-local conversation title kept by the server for agents that can't take one (a new client request and a field on `Conversation` marked as Brindle's, which every client would see): more than the request needs today; the tab's manual title already survives restarts. Flag 4.
- *Rejected:* renaming the conversation without touching the tab's manual title: a tab with a manual title from before wouldn't change, and `/rename` would look broken.

### 6. `/clear` and the manual title

A manual title named the cleared conversation (often through `/rename`), so `/clear` clears it when the zone is the tab's active zone, and the tab reads the new zone's title (the profile's name until the agent names it). A tab with several zones whose active zone isn't the cleared one keeps its title. Flag 5.

### 7. Design system

| Part | Follows (pinned reference, `ui/README.md`) | Differences |
| --- | --- | --- |
| `/clear` and `/rename` rows | shadcn `Command` item (https://ui.shadcn.com/docs/components/command), as `/exit`'s | The `Brindle` badge: approved Brindle addition (`agents-exit-command` decision 8) |
| Clear confirmation | shadcn `AlertDialog` (https://ui.shadcn.com/docs/components/alert-dialog), the close confirmation's | None: title, body and action text only |
| Rename prompt | the existing rename prompt | None |
| The notice after a clear | the existing transient notice line | None |

No gap to approve.

### 8. The dump (`testing R2`)

Rows show as `/clear    Start a new conversation in this zone  (Brindle)` and `/rename  <title>  Rename this conversation  (Brindle)`. A refused `/clear all` is `--- prompt … refusal="/clear takes nothing after it"`. A clear is seen through the existing lines (the zone's new session in `--- zones`, `--- agent` starting, `--- config` for the notice) and the confirmation as `--- confirm clear target=zone:ID busy=ID:working`.

### 9. Failures (`railway R5`, `R6`)

- The zone's profile is gone or is a terminal profile now: nothing ends; the notice line says the profile can't be started (`continuing_profile`'s rule).
- The conversation's directory is gone: `NewAgent::Chosen`'s existing failure ("A chosen directory that is gone when the agent starts"), shown in the zone.
- The new agent fails to start: the zone shows it as any start's failure; the old session has ended (as after Close Zone and a new zone).
- A rename refused or unsent: as today (decision 5).

### 10. Versions, restarts, crashes and upgrades (`process R1`–`R6`, `R12`, `R15`)

Nothing new crosses the wire or is stored: the server sees `CLOSE`, `SPAWN_AGENT` (with starting values, which `agents-option-defaults` already carries) and `AGENT_SET_TITLE` (`agents-session-info`). A Brindle crash between the `CLOSE` and the `SPAWN_AGENT` leaves what a crash after Close Zone leaves. An older Brindle sends `/clear` and `/rename` to the agent as prompts, as today.

### 11. Tests (`testing R1`, `R13`)

- **Unit (`commands.rs`):** `local_command` for `/clear`, `/brindle:clear`, `/clear all` (`TakesNothing`), `/rename Build` (`Rename(Some("Build"))`), `/rename   ` (`Rename(None)`), `/rename a b` (`Some("a b")`), `/rename` with a second line (`None`, a prompt), an agent `rename` and `clear` (still Brindle's); `completion` listing both, hiding the agent's `rename`, the hint; `completion_key` running a typed `/clear` and accepting `/rename`.
- **Unit (`spawn.rs`):** `clear_request` takes the conversation's directory, the zone's host and the session's values over the profile's; no conversation uses the start's directory.
- **Model:** `submit` → `Submit::Zone(ZoneRun::Rename(..))` while ready and streaming; `Clear` while streaming; `Nothing(TakesNothing)` for `/clear all`.
- **Entity and zone tree:** `AgentAsk::Clear` on an idle zone replaces its agent (old `Call::Close`, a new spawn with the values and directory) and keeps focus; on a working one emits `ClearZoneAsk`; `AgentAsk::Rename(Some)` reaches the tab's manual title and `set_title`.
- **E2E (`tests/e2e/cases/agent_clear_rename.rs`, `needs_fake_agent()`):** `agent-clear-idle` (one exchange, `/clear`: no earlier messages, a new session listed, the old one gone, the next prompt reaches a new `session/new`), `agent-clear-busy` (held turn: `confirm clear`, escape keeps it, confirm clears), `agent-clear-options` (mode changed, then `/clear`: the new `session/new` is followed by the mode set), `agent-rename` (`/rename Build`: the fake agent logs `session/set_title`, tab reads `Build`, no prompt; an agent without the capability: tab only), `agent-rename-prompt` (`/rename` alone opens the prompt holding the title).
- **Manual:** Claude and Codex: `/clear` then Agent Conversations… lists the old conversation; `/rename` shows in each agent's own list.

## Risks / Trade-offs

- [Copilot's own `/rename` is hidden and Copilot doesn't take a title] → its tab is named and its own list isn't; flag 2's alternative sends Copilot's command instead.
- [`/clear` restarts the agent process, slower than Claude Code's own] → the startup indicator shows it; flag 1.
- [An agent with no session list makes the cleared conversation unreachable from Brindle] → the same as Close Zone today; no notice claims otherwise.
- [A future agent offers a `clear` that is safe] → Brindle's still wins; the server keeps the agent's list, and the precedence is one rule in `commands.rs`.

## Migration Plan

Nothing to migrate. Before this change `/clear` and `/rename` reached the agent as prompts.

## Open Questions

Choices made as recommended, for the user to confirm (none changes the specs' shape):

1. **`/clear` starts a new agent process** rather than a second ACP session on the running one (decision 3). Recommended for now; a server-side reuse can come later behind the same request.
2. **Brindle's `/rename` hides the agent's**, Copilot's included (decision 2). Alternative: when the agent doesn't take a title but offers `rename`, send the agent `/rename TITLE` as a prompt as well.
3. **The session's current option values carry over** to the cleared conversation (decision 3). Alternative: the profile's starting values, as a new zone.
4. **No Brindle-only conversation title** for agents that can't take one; the tab's manual title is the fallback (decision 5).
5. **`/clear` clears the tab's manual title** when the zone is the tab's active zone (decision 6).
