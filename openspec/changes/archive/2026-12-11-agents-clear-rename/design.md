# Design

## Context

See proposal.md for why. Facts this design rests on, from `main` at a8ebf44e (2026-12-08):

- **Zone commands** (`agents-exit-command`): `src/agent/commands.rs` has `ZoneCommand { Exit }` with `ALL`, `name`, `long` (`brindle:exit`) and `description`; `CommandBy::Zone(..)` marks a completion row as Brindle's; `local_command` checks zone commands first (that change's decision 3: Brindle's wins over an agent's command of the same name, whose row is hidden); `Local::{Zone(cmd), TakesNothing { command }}`; `ChatModel::submit` gives `Submit::Zone(cmd)`, enter on a fully typed row `KeyOutcome::Zone(cmd)`; `Agent` maps `ZoneCommand::Exit` to `AgentAsk::Close`. That design said "the first command that takes [an argument] brings" its type.
- **What the agents offer** (`remote-agent/tests/fixtures/acp/`, the latest captures): `rename` is offered by Claude (claude-agent-acp 0.112/0.113), Codex (codex-acp 2.12.1/2.13, handled in the adapter by renaming the thread, hint `new name`) and Copilot (1.0.117+). No captured agent offers `clear`: claude-agent-acp hides Claude Code's built-in `/clear` (`HIDDEN_BUILT_IN_COMMANDS`: it "starts a new Claude Code session… so the ACP session ID no longer names the conversation (#705). A client opens a new session instead."), but a typed `/clear` still reaches Claude Code.
- **Titles** (`agents-session-info`): `AGENT_SET_TITLE` asks a ready agent whose conversation has `retitle` (`sessionCapabilities.title`: Claude 0.112+ and Codex 2.12+ advertise it; Copilot and Antigravity don't) to store a title through `session/set_title`. Rename Tab sets the tab's manual title and sends it to the active agent zone (`Workspace::rename_tab_at`, `ZoneTreeView::retitle_active`, `Agent::retitle`).
- **The reducer** (`remote-agent/src/acp/reduce/lifecycle.rs`): `Phase::{Spawning, Initializing, Creating { greeting }, Resuming, Loading, Applying { session, greeting, option, value, applied }, Ready { session }, Choosing { greeting }, LoginRequired, LoggingIn, Restarting, Refused, Broken, Exited, Lost}`. `Choosing` already sends `session/new` to an initialized, running agent when a client chooses a new conversation; `Applying` sets a new conversation's starting values (`Applied::Starting`) or a continued one's kept values (`Applied::Restoring`) before `Ready`. Cancelling a turn sends `session/cancel`, answers pending permissions `cancelled` and holds a waiting prompt.
- **ACP's `session/close`**: every current agent captured advertises `sessionCapabilities.close: {}` (Claude, Codex, Copilot, Antigravity; schema crate 1.22.0's `CloseSessionRequest`: the agent cancels ongoing work and frees the session). The server never sends it today.
- **The transcript** (`transcript/src/event.rs`): `Conversation` (id, cwd, continuation, title, usage, retitle, details) is replaced whole by a later one; `Trimmed { through, dropped }` drops entries; `Window` marks a page's fetchable earlier entries; `Commands`, `Options`, `Plan`, `PlanRemoved`, `Queue`. Every event is checkpointed as part of the log (`agents-session-recovery`, "Checkpoints append what changed").
- **Protocol 4 hasn't shipped.** The last release, v0.3.0 (2026-11-04), predates agent sessions; the agent series amends protocol 4 in place (decided 2026-11-25), as `agents-session-info`, `agents-plans`, `agents-directory-picker` and `agents-air-extensions` did. `agent-sessions`' "Transcript event forms are fixed for each protocol version" freezes protocol 4's kinds once a release ships it. A core and a Brindle on another machine (a remote endpoint) can be different builds, which is why `find_dirs` is a `WELCOME` flag.

## Goals / Non-Goals

**Goals:**
- `/clear` keeps the agent process: no new start, no login, no directory question, the same Brindle session, holder and zone.
- The old conversation is closed the way ACP says when the agent can, and is never lost from the agent's own store.
- `/rename` is offered only where it renames the agent's conversation, and never as a tab-only rename.
- `/clear` and `/rename` are zone commands like `/exit`: the same precedence, long names, badge, dump marks and "never sent as typed" rule.

**Non-Goals:** `/new` or `/reset` aliases; `/clear` or `/rename` in a zone whose input is read-only (an exited or lost agent; as `/exit`, `agents-exit-command` question 3); keeping the old conversation's entries reachable in Brindle's log; renaming a listed conversation from the palette (`agents-air-session-management`); a Brindle-only conversation title.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `MSG_AGENT_CLEAR` (69), its request and answers; `Welcome::clear` | pure, shared contract (codec) | `brindle-remote-protocol`, `src/client.rs` |
| `Event::Cleared { through }`, its fold, replay and page; fixtures; `fuzz.rs` | pure, shared contract | `brindle-transcript`, `transcript/src/event.rs` |
| The clear in the reducer: `Command::Clear`, `Phase::Ready`'s pending clear, `Phase::Creating { clearing }`, `Applied::Clearing`, the cut, `Refused::Clear*` | pure | `brindle-remote-agent`, `src/acp/reduce/{lifecycle, options, turn}.rs` |
| `session/close` and `sessionCapabilities.close` (v1) | pure | `src/acp/v1/{encode, decode}.rs`, `acp/forms.rs` |
| The checkpoint's pending clear | pure | `src/acp/checkpoint/state.rs` |
| `AGENT_CLEAR` handled by the core, the answer on the client's connection | shell (core loop handler) | `remote-agent/src/server/core/…` (the agent request handlers) |
| `ZoneCommand::{Clear, Rename}`, `Takes`, `ZoneRun`, `rename_route(conversation, commands) -> Option<RenameRoute>`, availability in `completion` and `local_command` | pure | `brindle`, `src/agent/commands.rs` |
| `Submit::Zone(ZoneRun)`, `KeyOutcome::Zone(ZoneRun)`, `Why::{TakesNothing, NoRename, NoClear}` | GPUI-free model | `src/agent/model/{prompt, options}.rs` |
| `Requests::clear`, `AgentLink::clear`, `Session::clear`, `Sent::Clear`, `Replied::ClearRefused` | shell | `src/agent/mod.rs`, `src/remote/`, `src/remote/local/{session, connection}.rs` |
| The clear confirmation, the tab's manual title, the "Rename conversation" prompt | shell (entities) | `src/zone_view.rs`, `src/workspace.rs` |

ACP is still decoded only in `acp/` (`ports R3`); wire envelopes stay in `src/server/client` (`types R9`). No crate reference or platform seam changes (`ports R1`, `R3`, `R4`). Every decision (what a submit is, which rename route, what the reducer does next, what the cut drops) is a pure function with unit tests in its file (`fcis R1`–`R3`).

## Decisions

### 1. `/clear` is a new ACP session on the same agent (the user, 2026-12-08)

The server, not the client, starts the new conversation: the agent process, its ACP connection, its holder and the Brindle session stay; only the ACP session changes. The reducer already knows how to send `session/new` to a running agent (`Choosing`) and to set values before `Ready` (`Applying`), so a clear is a path through existing phases, not a new kind of start.

*Rejected:* a new agent process for the zone (`replace_agent` with a fresh spawn), the previous design: slower (the agent's start, Claude's seconds), and it ends whatever the process held (MCP servers, background shells). *Rejected:* a second Brindle session sharing the process: one process per session is how holders, checkpoints and close policies are built.

### 2. The wire: `AGENT_CLEAR` and `cleared` (`process R4`–`R6`)

- **Request:** `AGENT_CLEAR { session }` → `OK` (the clear is under way; what follows arrives as transcript events) or `ERROR` with the reason (decision 6). Only the client that has the session attached may send it, as `AGENT_RETRY`.
- **Event:** `Event::Cleared { through: EntryId }`: every entry up to and including `through` belongs to a conversation that was cleared. Folding it drops those entries, the trimmed count, the plans, the queue and a held prompt, and leaves `Conversation`, `Commands` and `Options` to the events that follow it. A replay after a clear starts after the cut, so it carries no `Cleared`; a page never reaches before it (`Window.earlier` counts only kept entries after the cut). Its encoding: `{"kind":"cleared","through":N}`, with `"listed":true` added when the agent lists its conversations (so the client's notice can say the earlier one is under Agent Conversations…); a replay's says nothing of a list.
- **Why not `Trimmed`:** `Trimmed` means "the log was too long" and the zone says earlier entries were dropped; a cleared conversation must leave the zone empty, its plans and queue gone, with no such line. One new kind is clearer than a changed meaning of an old one (`process R5`).
- **Version.** Protocol 4 hasn't shipped, so per `process R5` ("a format that has shipped is frozen") and the series' decision of 2026-11-25 the request and the event amend protocol 4 in place. `WELCOME` gains `clear: bool` (set only on a connection that negotiated 4), and a client sends `AGENT_CLEAR` and offers `/clear` only to a core that set it, so a Brindle meeting an older core build on a remote endpoint never offers a clear it would refuse. A protocol 4 client of an older build attached to the same session meanwhile can't decode `cleared` (`Event::from_value` refuses an unknown kind), so its zone says it can no longer show the session ("A session Brindle can no longer show") until it is updated (risk below). The user chose this over a protocol 5 (2026-12-08).
- **Tests:** `transcript/tests/events.rs` with `cleared.json`; the fold and replay property tests with clears among other events; `remote-protocol`'s `AGENT_CLEAR` and `WELCOME` with and without `clear` byte for byte; both decoders fuzzed.

### 3. The reducer's path (`acp/reduce`; `fcis R1`–`R3`, `railway R5`)

- **From `Ready { session }`, no turn:** `Command::Clear` sends `session/new { cwd: conversation.cwd, mcpServers: [] }` (as `Choosing` does) and moves to `Creating { greeting, clearing: Some(Clearing { old: session, values }) }`, where `values` are the old session's current option values (the user, 2026-12-08: mode, model and the rest carry over). `AgentState` stays `Ready`-like for clients except that prompts sent meanwhile are queued, as "Prompts while the agent starts" queues them.
- **During a turn or a pending permission:** the client has already confirmed (decision 8). `Command::Clear` cancels the turn as `AGENT_CANCEL` does (holding a waiting prompt, answering permissions `cancelled`), records `pending_clear` on `Ready`, and sends `session/new` once the prompt's answer ends the turn. A second clear meanwhile is refused (`ClearBusy`).
- **On `session/new`'s answer:** the new session id; then `Applying { applied: Applied::Clearing, … }` sets each carried value the new session offers, in `agents-option-restore`'s order, with its notices for a value no longer offered; with none to set, straight on. Then, in one step: the log is cut (`Event::Cleared { through: last }`, then `Event::Conversation` for the new session, untitled, with the old `retitle`), `Phase::Ready { session: new }`, and `session/close { sessionId: old }` sent when `initialize` advertised `sessionCapabilities.close`. Its answer is logged and otherwise ignored: an error leaves the old session to the agent, as an agent without `close` does.
- **The cut keeps nothing of the old conversation** in Brindle's log: entries, attachments' kept text (released as trimmed entries' is), plans, usage. The agent's own store keeps the conversation; agents that list conversations list it.
- **A login demand:** a `-32000` answer (login needed) goes to `LoginRequired` with `AfterLogin::Clear`, as a start's does, and a login carries the clear on.
- **An agent that refuses a second session falls back to a restart** (the user, 2026-12-08). ACP v1 lets a client create several sessions on one connection, and none of the captured agents is known to refuse a second (capture request 1 checks each), but any other error answer to the clear's `session/new` is taken as such a refusal. Nothing is cut yet. The reducer adds an info notice, "AGENT couldn't start a second conversation (MESSAGE), so Brindle restarted it", hangs the agent up and respawns it as `restart_for_login` does: `Phase::Restarting { start: Start::Clear(Clearing { old, values }) }`. The new process has the same profile command, environment, host and directory: the Brindle session's own, which the server keeps. Its start is `session/new` (never a continue), then `Applying { applied: Applied::Clearing }` with the carried values, then the same one-step cut as above. No `session/close` is sent: the old process, and its session with it, has ended, and the agent's store keeps the old conversation, listable as after any clear.
- **When the restart fails** (the spawn fails, the new agent refuses `initialize` or its `session/new`, or exits before it is ready), nothing is cut: the log still holds the old conversation, and the session ends in the failed or exited state with that start's notice and stderr, as any failed start does. Because the old conversation is still the log's (its `Conversation` is unchanged), the zone's Continue conversation button offers it, as after any exit (`Start::Continue { log: Log::Kept }`): the user gets back the conversation they tried to clear, never an empty zone with no agent. A login demand from the restarted agent is `LoginRequired` with `AfterLogin::Clear`, as above.
- **`Start::Clear` in the checkpoint:** the start a respawn makes is already checkpointed (`checkpoint/state.rs`'s `start`); `clear` is added as an optional form carrying the old session id and values, so a core restart during the restart's start adopts it and goes on, and an older checkpoint decodes unchanged.

### 4. Restarts, crashes and upgrades (`process R1`–`R3`, `R12`)

- **The checkpoint** gains the optional `clearing` (the old session id and the values) on `Creating`, `Applying` and `Ready`'s `pending_clear`, format 1 amended, left out when absent so older checkpoints decode unchanged. The cut is an ordinary appended event.
- **A core restart mid-clear:** adoption with `session/new` out is today's adoption of `Creating` (the request's id is checkpointed; a late answer is an unknown id and ignored). Because nothing is cut before the new session is ready, the worst case is a zone that still shows the old conversation with a notice that the clear didn't finish; `/clear` can be sent again. A restart after the cut finds the new session in `Ready`, the old one perhaps not closed: it is left, as for an agent without `close`.
- **Brindle crash or quit:** the session, zone and layout are unchanged by a clear, so restore and reattach need nothing new; the replay starts at the cut with the new conversation.
- **Upgrade:** the new core adopts the checkpoint with its `clearing`; an older core never received a clear (`WELCOME` had no `clear`).

### 5. Zone commands that take text (`types R1`, `R2`, `R6`)

```rust
pub enum ZoneCommand { Exit, Clear, Rename }
pub enum Takes { Nothing, Line }            // ZoneCommand::takes
pub enum ZoneRun { Exit, Clear, Rename(Option<String>) }
pub enum RenameRoute { Title, AgentCommand }  // rename_route
pub enum Local { …, Zone(ZoneRun), TakesNothing { command: ZoneCommand }, Unavailable { command: ZoneCommand } }
```

- `local_command` reads the command's line: `Takes::Nothing` as before (`/clear all` is `TakesNothing`, the text kept); `Takes::Line` the rest of the line, trimmed, `None` when blank. More lines after the command's line make it a prompt.
- `ZoneRun` is what the model hands the entity, so a title can only reach `Rename` (`types R6`).
- Completion lists `/clear` ("Start a new conversation with this agent") and `/rename` ("Rename this conversation", hint `<title>`) when available (decisions 6, 7). Enter on a fully typed `/clear` runs it; enter on `/rename` writes `/rename ` for the title.

### 6. When `/clear` is offered

While the prompt input takes text (a ready agent, a running turn, a pending permission), the core's `WELCOME` has `clear`, and no clear is under way. Otherwise it isn't listed; a typed `/clear` is Brindle's and refused with the reason beside the input ("this server can't clear a conversation", "a clear is under way"), never sent to the agent, since Claude's would break the session. `/brindle:clear` likewise.

### 7. `/rename`: routes and availability (the user, 2026-12-08)

- `rename_route(conversation, agent_commands) -> Option<RenameRoute>` (pure): `Title` when the conversation has `retitle`; else `AgentCommand` when the agent's commands include one named `rename`; else `None`.
- **`Title`:** the tab takes `TITLE` as its manual title and `Agent::retitle` sends `AGENT_SET_TITLE`, the path Rename Tab uses (factored into one `Workspace::apply_tab_title`). No turn; it works during one.
- **`AgentCommand`** (Copilot): the tab takes `TITLE`, and Brindle sends the prompt `/rename TITLE` to the agent through `Requests::prompt`, exactly as if typed as the agent's own command. It costs a turn, shows as a user message and the agent's reply in the conversation, and the agent's own list is renamed by the agent. During a turn it is queued as any prompt; with the queue full it is refused as a prompt is, the text kept. When the agent's own title follows in `session_info_update`, the zone's title takes it.
- **`None`:** `/rename` isn't listed; `/rename …` is then not Brindle's, and is sent to the agent as the text it is, as any slash text the agent doesn't offer; `/brindle:rename` is refused with "this agent can't rename its conversation". Rename Tab stays as it is. No Brindle-only fallback (the user: "it won't meet expectations").
- **`/rename` alone** opens a prompt labelled "Rename conversation", holding the conversation's title (else the zone's), whose submit does what `/rename TITLE` does.
- **Precedence:** Brindle's `/rename` wins whenever it is offered, so Claude's, Codex's and Copilot's rows are hidden; for Copilot, Brindle's sends Copilot's command, so nothing is lost. Claude and Codex go by `Title` (no turn).

### 8. The client side of `/clear`

- The entity sends `Requests::clear` (`Sent::Clear`) when the agent is idle. While it works or waits for permission it emits `AgentAsk::ConfirmClear`; `Workspace` opens the close confirmation with `CloseTarget::Clear { tab, zone }`: "Clear the conversation?", "Claude is working. Clearing stops it and starts a new conversation.", Cancel focused, action "Clear". Confirming sends the request. The draft is emptied first, as for `/exit`.
- A refusal (`Replied::ClearRefused`) shows on the window's notice line.
- When the clear lands (`Cleared` folded), the tab's manual title is cleared if the zone is its tab's active zone (the user, 2026-12-08), and when the agent lists conversations the notice line says "Started a new conversation. The earlier one is under Agent Conversations…".
- The zone shows the agent as starting (the startup indicator's "starting a new conversation" step) between the `OK` and the cut.

### 9. Design system

| Part | Follows (pinned reference, `ui/README.md`) | Differences |
| --- | --- | --- |
| `/clear` and `/rename` rows | shadcn `Command` item (https://ui.shadcn.com/docs/components/command), as `/exit`'s | The `Brindle` badge: approved Brindle addition (`agents-exit-command` decision 8) |
| Clear confirmation | shadcn `AlertDialog` (https://ui.shadcn.com/docs/components/alert-dialog), the close confirmation's | None: title, body and action text only |
| "Rename conversation" prompt | the existing rename prompt | None: its label |
| The forwarded `/rename` | the conversation's user message and agent message | None |
| The notices | the transient notice line; the conversation's notice | None |

No gap to approve.

### 10. The dump (`testing R2`)

Rows show as `/clear    Start a new conversation with this agent  (Brindle)` and `/rename  <title>  Rename this conversation  (Brindle)`. Refusals show in `--- prompt … refusal="…"`. The confirmation is `--- confirm clear target=zone:ID busy=ID:working`. A clear shows through `--- conversation` (the new id) and the entries.

### 11. Tests (`testing R1`, `R6`, `R13`)

- **Transcript and protocol:** decision 2's list.
- **Reducer (unit, `acp/reduce`):** clear from idle (`session/new` in the cwd, values set, `Cleared`, new `Conversation`, `session/close` only when advertised); during a turn (cancel first, then new); an error answer (no cut, notice); `-32000` (login, then clear); a second clear refused; a value no longer offered (notice); a clear in every other phase refused by name. Replay tests over a scripted capture.
- **Checkpoint:** round trip with `clearing` in each phase; adoption mid-clear.
- **Real roles** (`remote-agent/tests/agents.rs`, fake ACP agent): `AGENT_CLEAR` reaches a second `session/new` on the same process (same pid), then `session/close`; `LIST` shows the new conversation; a SIGKILLed core mid-clear leaves the old conversation and a notice.
- **Client unit and model:** `local_command` and `completion` for both commands, availability (`WELCOME` without `clear`; each rename route), `rename_route`; `submit` results; refusals.
- **Entity, zone tree, Workspace (GPUI test windows):** idle clear sends `Call::Clear`; busy opens the confirmation; `Cleared` clears the manual title; `/rename` by `Title` (manual title and `set_title`), by `AgentCommand` (a prompt `/rename Build`), unavailable (sent as text); `/rename` alone opens the prompt.
- **E2E** (`tests/e2e/cases/agent_clear_rename.rs`, `needs_fake_agent()`, debug build): `agent-clear-idle`, `agent-clear-busy`, `agent-clear-options`, `agent-clear-restart` (the fake agent refuses the second `session/new`: the notice, a new pid, the options carried, the old entries gone), `agent-clear-restart-fails` (the restarted agent refuses `initialize`: the old conversation shown, Continue conversation offered), `agent-rename-title`, `agent-rename-command` (the fake agent without the title capability, offering `rename`), `agent-rename-none`.
- **Manual:** Claude, Codex, Copilot, Antigravity: `/clear` keeps the process, the old conversation is listed; `/rename` in each agent's own list.

### Capture requests

1. Claude, Codex, Copilot and Antigravity: `initialize`, `session/new`, a prompt, a second `session/new` on the same connection, a prompt in it, `session/close` of the first, then `session/list`. Record each answer, whether the first session's updates stop, and whether the first conversation is listed.
2. Copilot: `/rename Build` as a prompt: its reply, any `session_info_update`, and `session/list` after.

Captured 2026-12-11 on Windows by `scripts/capture-clear-rename.py`, the logs in `remote-agent/tests/fixtures/acp/` (`*-two-sessions.log`, `copilot-1.0.124-rename-command.log`):

| Agent | A second `session/new` on one connection | `session/close` of the first | The first's updates after its close | The first conversation in `session/list` |
| --- | --- | --- | --- | --- |
| Claude (claude-agent-acp 0.117.0) | a new session, which prompts normally | `{}` | none in 5 s | listed, with its title |
| Codex (codex-acp 2.13.0) | the same | `{}` | none | listed |
| Copilot 1.0.123 | the same | `{}` | none | listed |
| Antigravity 1.5.27 | the same | `{}` | none | listed |

- Every agent advertises `sessionCapabilities.close` and accepts a second session: none needs the restart fallback today.
- Antigravity's `session/list` ignores `cwd`: it listed 34 conversations, the user's from other directories among them (its `cwd`s are `/C:/…`). The log keeps the capture's two and replaces the rest with `redacted-N` entries of the same shape and `updatedAt`.
- Copilot's `/rename Build` (1.0.124) is a command, not a turn: the reply is the text "Session renamed to: Build", one `session_info_update` with `title: "Build"`, and a `stopReason` with no usage. A session with no other turn isn't listed afterwards (`session/list` gave none for the directory).
- What follows for the design: the restart fallback stays (decision 4), though none of today's agents needs it. The reducer plays each capture's second conversation as a clear (`acp/reduce/clear.rs`); the hand-written `handwritten-clear.log` stays only for a clear whose model was set before it, which no capture does. A list compares a Windows directory however it is written (`/C:/…`, either separator, any case), so Antigravity's own conversations are found under Agent Conversations and other directories' are still left out (`acp/reduce/list.rs`, `same_dir`). Copilot's `/rename` needs nothing more: Brindle's `/rename` sends it as a prompt and the tab takes the title; a conversation whose only prompt was `/rename` isn't in Copilot's own list, which is Copilot's.
- The logs are scrubbed as the fixtures are: the user's name in paths is `user`, emails are `user@example.com`, and Claude's "Remote Control connected" links are `session_REDACTED`.

## Risks / Trade-offs

- [An older client build attached to the same session can no longer show it after a clear] → only when two Brindle builds share one server's session, before protocol 4 ships; the user accepted this for unshipped protocol 4.
- [The restart fallback ends whatever the old process held (MCP servers, background shells)] → only for an agent that refuses a second session, and the notice says it restarted.
- [The old ACP session is left in an agent without `close`] → the agent holds it until its process ends; every captured agent advertises `close`.
- [The forwarded `/rename` costs a turn on Copilot] → it is the agent's own command, which is what typing it does today; Claude and Codex take a title without one.
- [A clear during a turn cancels work] → it asks first.
- [A future agent offers a safe `clear`] → Brindle's still wins; the precedence is one rule in `commands.rs`.

## Migration Plan

Nothing to migrate. Before this change `/clear` and `/rename` reached the agent as prompts. Checkpoints from before decode with no clear.

## Open Questions

The user settled the five earlier questions on 2026-12-08: `/clear` uses the same agent process; `/rename` forwards to an agent's own `rename` command when the agent can't take a title; `/clear` keeps the session's options; no Brindle-only rename (`/rename` isn't offered where it can't rename the agent's conversation); `/clear` resets a manual tab title.

The user settled the follow-ups on 2026-12-08: protocol 4 is amended in place with `WELCOME`'s `clear` flag (decision 2); an agent that refuses a second session falls back to restarting its process, with a notice saying why, and a failed restart leaves the old conversation to continue (decision 3); the old conversation's entries are cut from Brindle's log (decision 3).

None is open.
