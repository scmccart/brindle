# Design

## Context

See `proposal.md` for why, and its "What is possible" for the research's findings per agent. This section adds what the design rests on.

**The protocol** (`agent-client-protocol-schema` 1.22.0, which Brindle pins):

- `session/new`, `session/load`, `session/resume` and `session/fork` each carry a `cwd`; nothing else does. v1's load and resume leave a `cwd` different from the session's unspecified; v2's resume says the client MUST send the session's own and the agent MAY refuse another with `-32602`. `session/fork` (unstable in v1) is "set up with the request's `cwd`, `additionalDirectories`, and `mcpServers`", like `session/new`, and the Session Fork RFD names a different `cwd` as something an agent may refuse, so asking is conformant and a refusal is an ordinary answer.
- `session_info_update` deliberately carries no directory (Subagents RFD), so an agent can't tell the client it moved; only a subagent's `SubagentUpdate.cwd` reports one. An agent's own `/cwd` (Copilot) or `/cd` (Claude Code; unverified through the adapter) would leave Brindle with the old directory.

**Per agent, what the routes rest on** (live capture: Windows, ACP v1, branch `capture/feedback-batch-20261217` at `f0ec50ed`, job A; source: the adapters at the commits in the research report):

| Agent | Offers (live `initialize`) | Fork into D | Load/resume into B/C | Notes |
|---|---|---|---|---|
| Claude 0.118.1 | load; fork, resume, close, list, additionalDirectories, … | moves, history kept [live] | moves, history kept; **model reset to the default** [live] | the adapter looks transcripts up in every project folder (source) |
| Codex 2.16.1 | load; fork, resume, close, list, additionalDirectories, … | moves [live] | moves [live] | reads project config from its **process** directory (source, `CodexErrorExplanations.ts`) |
| Copilot 1.0.127 | load; close, list | not offered | in the same process: `-32602` "already loaded"; from a fresh process: moves, history kept [live] | `/cwd` and `/add-dir` work in-session [live] |
| Antigravity 1.5.27 | load; fork, resume, close, list, additionalDirectories | **moves, history kept** [live] | **answers success, tools stay in the old directory** [live] | closed source; its changelog strings name `session/fork` |
| Gemini 0.71.1 | load (source) | not offered | a load elsewhere should fail: storage is per directory (source) | not captured; login expired here |

**Brindle today** (at `0fb8590e`):

- The fork: `AGENT_FORK {req, session, entry?}` → `acp/reduce/fork.rs` sends `session/fork` with `conversation_cwd()` (the source's), closes the new session on this agent when it offers `close`, and answers `AGENT_FORKED {conversation: {id, cwd}}`; the window asks where to open it and the new zone continues it with `SPAWN_AGENT.conversation` (`ConversationAsk::Forked`, `place_agent`).
- The restart: `AGENT_RESTART` steps `Input::Restart` and makes the session `Life::Restarting`; `send_restart` sends a `SPAWN_PIPES` under the same session id **in the conversation's `cwd`**; at `initialize`'s answer `choose` picks `session/resume`, else `session/load`, never `session/new`. A restart's reason is `Restart::{Login, Clear, Alone}`, checkpointed as `restart`, and `policy::processes::restart_plan` says whether the shared process retires and how the member starts again.
- The clear: `AGENT_CLEAR` sends `session/new` in the conversation's `cwd` on the running agent, cuts the log (`Event::Cleared`), sets the carried values again, and closes the old session; an error falls back to a restart.
- Kept values: a continue whose conversation is the transcript's restores `kept` (`restore.rs`); values for another conversation come as `brought` (`AgentSession::bringing`).
- The directory: `Conversation { id, cwd, … }` in the transcript; the session's meta `cwd` (the listing, `AGENT_FIND_FILES`, client terminals' default, the agent-files reader's project folder); `Agent::directory()` in Brindle, fixed per session today; `RecentStore` per host.
- After `profiles-ask-directory`: the directory palette is `src/directory_palette.rs` (`DirectoryModel`, `DirChoice`), opened by `workspace/directory.rs`'s `ask_directory(…, then: DirThen::{Tab, Split})`.
- Agents are recognized by their exact `initialize` `agentInfo.name` (`agent_files::Source::of`: Claude's adapter scoped or not, Codex's, `Copilot`); Antigravity names itself `Antigravity ACP Server` in fixtures.

## Goals / Non-Goals

**Goals:**

- A move that keeps the session's history wherever the agent allows it, and says plainly when it can't.
- One decision, pure and table-tested, for which route each agent takes; no route chosen because a request "succeeded".
- Every outcome a closed value, shown in the zone that asked; a failed move leaves the session where it was.

**Non-Goals:**

- Moving while a turn runs, or moving an ended agent (Continue first, then move).
- Following an agent's own `/cwd` or `/cd`: ACP gives Brindle no way to learn of it.
- "Add Directory to Session…" (`additionalDirectories`): a separate follow-up.
- Moving to another host: a different session on another terminal server, not a move.
- Asking the agent to write the handoff summary (Open Questions).

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `AgentMove`, `MoveRoute`, `Welcome.move` | codec and shared types (`process R6`) | `brindle-remote-protocol`, `remote-protocol/src/client.rs` |
| `Event::Moved`, `Conversation.moves` | transcript types (pure crate, `fcis R4`) | `brindle-transcript`, `transcript/src/event.rs`, folded in `fold.rs` |
| `KnownAgent::of`, `route(facts) -> MoveRoute`, the move's steps and `MoveFailure` | pure (`fcis R1`; whole reducer module in `PURE_MODULES`) | `brindle-remote-agent`, `remote-agent/src/acp/reduce/moving.rs` (new) |
| `Restart::Move`, `restart_plan`'s row for it (never join) | pure policy | `remote-agent/src/server/core/policy/processes.rs` |
| `AGENT_MOVE` handling, the directory check, `WELCOME.move`, meta `cwd` | server role (loop) | `remote-agent/src/server/core/agents.rs` |
| The checkpoint's `restart: "move"` and its target | pure codec | `remote-agent/src/acp/checkpoint/` |
| Sending `AGENT_MOVE`, routing its answer | client (`types R9`) | `brindle`, `src/server/client` |
| `MoveFlow` (refusals, the pending move, the handoff summary, the dump line) | GPUI-free model (`fcis R1`, `R5`) | `src/agent/model/moving.rs` (new) |
| `DirThen::Move`, the palette's rows for a move | pure model + shell | `src/directory_palette.rs`, `src/workspace/directory.rs` |
| The command, the confirmation, the notice line, the prompt input's summary | shell (entities), composes only (`design R5`) | `src/actions.rs`, `src/workspace.rs` (`CloseTarget::Move`), `src/agent/mod.rs` |
| Copying kept values to a fork's id; recording the recent directory | shell over pure stores | `src/agent/options_store.rs`, `src/recent_dirs.rs` |

## Decisions

### 1. Build it as one "Move" command, not a passthrough or a widened scope

The research's options were: (a) pass the agents' own `/cd`, `/cwd` through; (b) restart the agent with the new `cwd`; (c) fork into the new `cwd`; (d) a new session with a handoff; (e) `additionalDirectories`; (f) a `cd` in a tool. (a) leaves Brindle with the old directory everywhere and exists only for Copilot (and maybe Claude); (f) is dead (every agent starts each tool call in the session's directory, and Claude resets a `cd` out of its allowed directories); (e) widens the session without moving it (relative paths, `AGENTS.md`/`CLAUDE.md`, project config and git context stay) and is the separate follow-up. So the command combines (c), (b) and (d), each where it is known to work.

### 2. The route is a pure decision over offers and a table of known agents (`fcis R1`, `types R1`, `R2`)

```rust
pub enum KnownAgent { Claude, Codex, Copilot, Antigravity, Gemini, Other }
pub enum MoveRoute { Fork, Reopen, Handoff }
pub struct MoveFacts { pub agent: KnownAgent, pub forks: bool, pub continuation: Continuation }
pub fn route(facts: &MoveFacts) -> MoveRoute;
```

`KnownAgent::of(name)` matches the exact `agentInfo.name`, as `Source::of` does (Claude's adapter scoped or not, the old `@zed-industries/claude-code-acp`, Codex's, `Copilot`, `Antigravity ACP Server`; Gemini's name is taken from the live check in task 1.5, else from its source). The table, with every `KnownAgent` arm named (`railway R3`):

| Agent | Offers fork | Offers load/resume, no fork | Neither |
| --- | --- | --- | --- |
| Claude, Codex | `Fork` | `Reopen` | `Handoff` |
| Copilot | `Fork` | `Reopen` | `Handoff` |
| Antigravity | `Fork` | **`Handoff`** (load and resume answer success and don't move: blocked) | `Handoff` |
| Gemini, `Other` | `Fork` | `Handoff` (not known to move; a success proves nothing) | `Handoff` |

`Fork` is preferred wherever it's offered: it is the only route ACP sanctions for a new directory (v2's resume forbids it), it works for every agent that offers it in the captures, and an agent that refuses a different `cwd` refuses visibly rather than silently. `Reopen` is allowed only for agents captured moving by it. The alternative, `Reopen` first for Claude and Codex, would keep the session id but rely on behaviour v2 makes non-conformant (Open Questions).

The core computes it at every `initialize` answer and puts it on the session's record, `Conversation.moves` (decision 6), so Brindle shows the right confirmation; `AGENT_MOVE` names the route the client saw and the core refuses a different one (`RouteChanged`), so a person who confirmed a handoff never gets something else, nor the reverse. Table-tested over every `KnownAgent` × offer combination, and against the `initialize` answers of the live captures (redacted fixtures, task 1.6).

### 3. The command and the palette

`agent_move_session` ("Move Agent Session to Directory…") is listed while an agent zone has focus on a core with `WELCOME.move` and a session record with `moves`. Whether it can run now is `MoveFlow::can_move(facts) -> Result<(), MoveRefusal>` (pure), where

```rust
pub enum MoveRefusal { TurnRunning, PromptWaiting, NotReady, Busy(Busy), AlreadyThere { dir: String } }
pub enum Busy { Fork, Clear, Move, Rewind }
```

each with its words on the notice line (`railway R6`, `R8`: "Can't move the session while the agent works: stop the turn or wait for it"). Otherwise `ask_directory(profile, host, then: DirThen::Move { zone })` opens the palette of `profiles-ask-directory` titled `Move session to…`: its `DirectoryModel` gains `exclude: Option<String>`, which drops the zone's own directory from the rows (compared as recent directories are, `agents-directory-normalization`), and a typed path equal to it gives `AlreadyThere`. Choosing a directory sends the move (`Fork`, `Reopen`) or opens the confirmation (`Handoff`, decision 5). Typed paths are checked with `FIND_DIRS` as for a new zone; offline hosts don't apply, since a move needs the core.

### 4. The core's move (`fcis R1`; `process R8`, `R13`)

`AGENT_MOVE {req, session, cwd, route, command, args, env, terminals?, suggestions?, alone?}` carries what `AGENT_RESTART` does, since every route starts a new agent process. The core (attached client, protocol 4, not stopping) first calls `platform::required_directory(cwd)`: a missing directory is `ERROR "<dir> isn't a directory here"` (as `SPAWN_AGENT.cwd_required`), and the absolute directory in the host's normal form goes on. Then it steps `Command::Move { req, to, route }`. The reducer (`moving.rs`) refuses with `Refused::{NotReady, StopTurnFirst, ManageBusy, MoveSameDirectory, MoveRouteChanged}`, sending nothing; otherwise it answers `OK` (under way) and:

- **`Fork`:** `Phase::Moving(Moving::Forking { to })` sends `session/fork { sessionId, cwd: to, mcpServers, additionalDirectories }` (the same params a new session gets, so the attachments directory follows). An error answer is `MoveFailure::ForkRefused(words)`: the phase goes back to `Ready`, nothing else changed. A usable id `F` goes to the restart below with `conversation: F`, `bringing` the session's `kept` values so `restore` sets them back for `F` (Claude's load reset).
- **`Reopen`:** straight to the restart with the session's own id.
- **`Handoff`:** the restart with no conversation: the new process gets `session/new` in `to` instead of `choose`, as a clear's fallback does (`Start::Clear` with the target), carrying the option values as `Clearing.values`.

The restart is `Restart::Move(Moving { from, to, route, conversation })`: the member leaves its process (`session/close` of the source when offered, as any leaving member; a sole member's process ends), and `restart_plan` makes the new start a **`Start`, never a `Join`**, spawned in `to` (`SPAWN_PIPES cwd`). Never joining is what Copilot needs (a process that has the session refuses to load it again) and what Codex wants (it reads project config from its process directory). The new process is joinable afterwards by later starts with the same `ProcessKey`, as any process is, unless `alone`.

At the new process's ready (`become_ready`): the transcript gets `Event::Moved { from, to, route }` (after `Cleared` for a handoff), then the `Conversation` record with `id` (the fork's, the same, or the new session's) and `cwd: to`; the core sets the meta's `cwd` (`SET_META`), so the listing, file searches, client terminals and the agent-files reader use `to`. Until then the record keeps `from`, so a failure needs no undo.

```rust
pub enum MoveFailure {
    ForkRefused(String),                       // still running in `from`
    StartFailed { to: String, words: String }, // the new process didn't start in `to`
    ContinueRefused { to: String, words: String }, // resume/load (or session/new) refused in `to`
}
```

`StartFailed` and `ContinueRefused` end the agent as a refused continue does today (`Exited`, kept continuable by `end_fate`), with the notice "the session couldn't be moved to DIR: …"; the record still names `from`, so Continue session resumes it there. A fork's `F` then exists in the agent's own list under `to`; the notice says so ("its fork is under Agent Sessions… in DIR"). Each failure is a notice in the log (so every client and a reattach see it) and, for `ForkRefused`, also the managed answer's words on the asking client's notice line.

### 5. The handoff and its summary

Decided **in scope**, not disabled: the cost is small (the route is a clear's `session/new` in a new process, which exists, plus one pure function in Brindle), and without it Gemini and unknown agents can't be moved at all. What makes it acceptable is that nothing goes to the agent without the person:

1. Choosing a directory for a `Handoff` session opens the close confirmation (`CloseTarget::Move`, the Alert Dialog pattern, Cancel focused), titled `Start a new session in DIR?`: "This agent can't take a session to another directory. Brindle will start a new session in DIR; the agent won't remember this one, which stays under Agent Sessions…. A summary of it will be put in the prompt input for you to edit and send." Action `Move`.
2. On `Move`, Brindle builds the summary at once from the chat it shows, `handoff_summary(&HandoffFacts) -> String` (pure, in `moving.rs`), and keeps it in `MoveFlow::Pending { summary }`. `HandoffFacts` holds the two directories, the title, the user messages' first lines (all, newest last) and the last agent message's text. The summary is Markdown: a line "I moved this work from `OLD` to `NEW`; you won't have the earlier session, titled TITLE. What it covered:", the prompts as a list, then "Your last answer:" and that text. It is cut to 4 KiB (`agents-user-bubble-one-part`'s one-part bound): the last answer to 1,500 bytes first, then the oldest prompts, each cut at a character boundary with `…`.
3. At the `Moved` event the summary goes into the prompt input, before any draft there, followed by a blank line and the draft (the input's own `set_text`, cursor at the end). It is not sent; the person edits, sends or deletes it. A Brindle quit or crash between the two loses the summary (memory only), and the zone shows the new session with an empty input; the earlier session is still listed.

Rejected: asking the old agent for a summary before moving (costs a turn and tokens, may run tools, the result isn't the person's to see first unless held, and needs a ready agent in the old directory); attaching an exported transcript (larger, and the export isn't built). Both remain Open Questions.

### 6. The wire (`process R4`–`R6`)

- `AGENT_MOVE` (client → core, **80**; no open change claims it, checked 2026-12-17): `req, session, cwd, route, command, args, env, terminals?, suggestions?, alone?`, `route` one of `"fork" | "reopen" | "handoff"` (`MoveRoute`, an unknown value a decode error, never a panic). → `OK` (under way) or `ERROR`.
- `WELCOME.move?` (`policy::offers_move`), set only on a connection that negotiated 4.
- `HELLO.move?`: the client takes the `moved` event and `Conversation.moves` (as `HELLO.process_info` asks for `PROCESS`). Brindle sets it on every `HELLO`; it is omitted when false, so older `HELLO`s encode as before.
- The transcript: `Event::Moved { from, to, route }` (`"moved"`), and `Conversation.moves: Option<MoveRoute>` (`None` from a core that doesn't move sessions), left out when `None` so a record encodes as before. Both are carried by `brindle-remote-protocol` without reading, as the transcript's other events.
- **Gated per client** (spec `agent-sessions` "Transcript event forms are fixed for each protocol version", modified): `moved` is a new event kind and `MoveRoute` new values in a protocol that 0.4.0 shipped, and the client's decoder refuses an unknown kind (`Event::from_value` returns a `DecodeError`, which `src/agent/shared.rs` turns into `Broken`). So the core's send path, a pure `events_for(takes_moves: bool, events) -> events` in `server/core/` applied to `TRANSCRIPT`, replay and `AGENT_PAGE` alike, leaves `moved` events out and strips `moves` from `Conversation` records for a client whose `HELLO` lacked `move`. The log itself keeps them. The core writes the moved notice (`Moved to DIR; the agent kept the session` or `…; the agent started a new session`, decision 8's table) as an info notice entry of the log right after `Moved`, as it writes a failure's notice, so no client words it from `Moved`. What a client without `move` still receives is that notice entry and the `Conversation` record with the new `cwd`, both protocol 4's first forms.
- The agent checkpoint: `Phase::Moving` is not checkpointed (as the fork, decision 9); `Restart::Move` is, as `"restart": "move"` with `"moving": {from, to, route, conversation?}`, and `Start::Clear`'s target likewise.

These amend client protocol 4 and the agent checkpoint format (2) in place, per the user's rule that protocols and checkpoint formats aren't binding while the user is their only consumer, though 0.4.0 shipped protocol 4 (as `agents-git-status` and `profiles-ask-directory` do). Versions meeting: a new client and a core of 0.4.0 or earlier: no `move` in `WELCOME`, so the command isn't listed; an old client and a new core: its `HELLO` has no `move`, so it never sends `AGENT_MOVE` (no `WELCOME.move` is read either) and never receives `moved` or `moves`, which its decoder would refuse (an unknown event kind breaks the session, `railway R5`), but it sees a session moved by another client through the notice and the record's new `cwd`; an old checkpoint has no `move` restart; a new checkpoint read by an older core after a downgrade fails as an unknown restart reason, which today's checkpoint decode already turns into a failed adoption of that session, shown in its zone (no reader for the old state, per the same rule).

Transcripts in `remote-protocol/tests/transcripts.rs`: `client-agent-move-fork`, `client-agent-move-reopen`, `client-agent-move-handoff` (every optional field), `client-agent-move-refused` (the `ERROR`), `client-welcome-move`, `client-hello-move`; existing `HELLO`, `WELCOME` and `AGENT_*` transcripts unchanged byte for byte. In the core: `events_for`'s unit tests (a `moved` event dropped and `moves` stripped for a client without `HELLO.move`, both kept for one with it, every other event unchanged), and a real-process test with two clients attached across a move, the one without `move` decoding every frame with the protocol 4 decoder as first released. In `brindle-transcript`: the `moved` event's and `moves`' encodings pinned, a record without `moves` unchanged. Decoders of `AgentMove` and the event join `fuzz.rs`.

### 7. What follows the directory (`types R10`)

`Agent::directory()` in Brindle is no longer fixed per session: it is the current `Conversation.cwd` once a record exists, else the spawn's (the breadcrumb, its tooltip, the label's cut, and `agents-git-status`'s `DirectoryChanged` when built). What Brindle records to restore the zone (its server session, and the conversation it continues in a new session when the server lost it) takes the new directory with the conversation, so a restored zone continues in it (task 4.4 finds every such record). At `Moved` Brindle records `to` as the host's most recent agent directory, and for a fork copies the `AgentOptionsStore` values from the source's id to `F`, so a later continue of `F` into a new session brings them (`agents-option-restore-fresh`). On the core, the meta's `cwd` (decision 4). The refresh of each derived value is the `Moved` event and the record that follows it.

### 8. What the zone shows (`railway R6`)

| Moment | Zone |
| --- | --- |
| Refused before sending (`MoveRefusal`, a core `ERROR`) | the notice line, the session unchanged |
| Under way | the start steps of a continue ("Moving the session to DIR", then "Continuing the session" or "Opening a new session"), the prompt input taking a prompt to queue as while starting |
| `Moved`, history kept | the chat, then the info notice `Moved to DIR; the agent kept the session`, then any set-back notices |
| `Moved`, handoff | the chat cut as a clear leaves it, the notice `Moved to DIR; the agent started a new session`, the summary in the prompt input |
| `ForkRefused` | the notice line ("The session couldn't be moved: …"), still ready in the old directory |
| `StartFailed`, `ContinueRefused` | the ended zone with the notice, Continue session offered (in the old directory) |

`MoveFlow` is `Idle | Asking | Confirming { to } | Pending { to, route, summary: Option<String> }`, so a summary exists only for a handoff under way (`types R1`). The dump gains `--- move zone=ID state=idle|asking|confirming|pending route=fork|reopen|handoff to="…"` and the moved notice is in the chat's dump as any notice.

### 9. Core restart, Brindle crash, upgrade (`process R1`–`R3`, `R12`)

- `Forking` isn't checkpointed: a core killed while the agent forks adopts the session in `Ready` in the old directory; the fork's answer, if it comes, is for no request and dropped. The agent may have made `F`, which is then in its list. Brindle's pending move ends when its connection is lost (`MoveFlow` back to `Idle`, the notice "the move was interrupted; the session is still in DIR").
- `Restart::Move` is checkpointed after its `SPAWN_PIPES`, as a continuing restart is, so a killed core's successor greets the new process and finishes the move; a step-down checkpoints it the same way.
- A Brindle crash: the core finishes the move; the reattach replays the log with `Moved`. Only a handoff's summary is lost.
- Nothing new is stored on the host but the checkpoint's fields; the holder stays opaque (`process R1`).

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| `Move Agent Session to Directory…` | Command item, https://ui.shadcn.com/docs/components/command | none |
| The move's directory palette | Command (a dialog of a filtered list), as `profiles-ask-directory`'s palette | none |
| The handoff confirmation | Alert Dialog, https://ui.shadcn.com/docs/components/alert-dialog, through the close confirmation as rewind's is | none |
| The refusals and failures | the zone's notice line and the chat's notices, as today | none (unchanged parts) |
| The summary in the prompt input | AI Elements Prompt Input, https://ai-sdk.dev/elements/components/prompt-input, as the input today | none |
| The breadcrumb's directory | Breadcrumb, as today | none (its text changes) |

No gap: G36 isn't needed.

## Risks / Trade-offs

- [The fork route changes the session id; the source stays in the old directory's list] → the notice says the agent kept the session; the source is a normal listed session the person can archive. Reopen would keep the id but isn't conformant in v2 (Open Questions).
- [An agent Brindle doesn't know that offers fork might accept a new `cwd` and not move, as Antigravity's load does] → fork is the protocol's own route and every captured agent honours it; the live check list and the manual check cover new agents as they come. A table row can block it per agent if one turns up.
- [The handoff summary is a poor substitute for the history] → it says so in the confirmation, is the person's to edit, and nothing goes without them; the earlier session stays listed.
- [Closing the source before the new process is ready means a failed move ends the agent] → the record keeps the old directory, so Continue session puts it back; running both at once would need two agents per session, which the core doesn't have.
- [Claude's trust prompt for a directory it never trusted (SDK mode)] → unverified (task 1.1); if it asks, it comes as a permission or a question the zone already shows.
- [Codex forked in a process started in the old directory picks up the old project config] → the fork's own continue runs in a new process started in the new directory, so the old process only makes the copy (task 1.2 checks it).
- [Gemini's route rests on source reading only] → `Handoff` needs nothing from Gemini but `session/new`; task 1.5 confirms the name and the refused load if Gemini can be logged in on the peer.

## Migration Plan

Nothing migrates. A core without `WELCOME.move` doesn't list the command. Rollback: an older Brindle ignores `moves` and `moved`; an older core never sees `AGENT_MOVE`; a checkpoint with a move restart fails adoption of that one session on a downgraded core, which shows in its zone.

## Open Questions

- **Build or not** (the proposal's status): the user's call after review.
- Should Claude and Codex take `Reopen` before `Fork`, keeping the session id? Recommended no while ACP v2 forbids a different `cwd` on resume; one row of the table if the user wants it.
- Should a handoff ask the old agent for a summary instead of Brindle's own, shown for review before the move? Recommended only if Brindle's summary proves too thin in use.
- Should a fork's source be archived on its own after a successful move? Recommended no: archiving is the person's choice, and not every agent offers it.
