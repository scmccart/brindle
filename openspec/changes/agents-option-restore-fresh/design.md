# Design

## Context

See proposal.md for why. Facts this design rests on, from main at 09a38877:

- **The restore exists for a continue in the session's own log** (`agents-option-restore`). The reducer keeps `AgentSession::kept: Vec<KeptValue>` (`acp/reduce/restore.rs`: `{ id, name, value: OptionValue, shown }`), taken by `kept_values` whenever `replace_options` compares modes (`Compare::Held`/`Kept`), never from a load's replay or updates before a start's answer, a select's value that is none of its choices keeping the earlier one. `ready` (`acp/reduce/lifecycle.rs`) sets them back for `Opened::Continued` when `Step::restores(session)`: `kept` isn't empty and the transcript's conversation is `session`. It copies `kept` into `restoring` and runs `apply_restoring` (`Phase::Applying` with `Applied::Restoring`), model first (`next_restoring`), matching by id and exact value (`resolve_kept`), each set-back an info notice (`set_back`), each miss a warning (`Unkept`), the mode notices held until `restored`. `kept` and `restoring` are checkpointed (format 2).
- **A continue into a new session has a fresh log** (`Log::Fresh`): `SPAWN_AGENT` with `conversation: Some(AgentConversation { id, cwd })` (a conversation chosen in the palette opening in a new tab, a respawn after the server lost the session: `spawn::continuing`), or a choosing session (`SPAWN_AGENT` `start: choose`) answered by `AGENT_CHOOSE { conversation: Some(id) }` (`-c`, `-r`, a choosing zone's list), which `Step::choose_conversation` turns into `Start::Continue { log: Log::Fresh }`. The transcript then has no conversation before the answer, so `restores` is false and nothing is set back.
- **Brindle's zone** sees the transcript: `Event::Conversation` (the conversation's id), `Event::Options` (the agent's options, the stop's empty list included), and `AgentState::Ready`. It doesn't see `kept`.
- **The shared crates never reference each other** (`ports R1`): `kept_values` works on `brindle_transcript::SessionOption` and builds `brindle_remote_protocol`'s `OptionValue`, so it can't move into either shared crate as it is.
- **Client protocol 4 and checkpoint format 2 are unreleased** (v0.3.0 predates the terminal server's agents), so both are amended in place: fields additive, optional, omitted when empty.
- **Re-read at f66b142a** (task 1.1, on `agents-option-memory`'s branch): none of the above moved. `agent_options.rs` and `session.rs`'s `AgentOptionsStore` exist with `[[profiles]]` alone, so this change adds `[[conversations]]` beside it and takes nothing from `agents-option-memory`'s design. No message number is claimed: the new fields ride on `SPAWN_AGENT` and `AGENT_CHOOSE`, and the new fixture's name, `client-agent-kept-values`, was free.

## Goals / Non-Goals

**Goals:** a conversation continued into a new session runs on the values it last had in this Brindle, whatever the agent restores and whatever lost the old session (a reboot, a stopped server, a closed tab); the server sets them back before the agent is ready, through the existing restore, so a queued or `-p` prompt runs with them; a conversation Brindle never showed is untouched.

**Non-Goals:** values for conversations never shown by this Brindle, or shown by another machine's Brindle; detecting a conversation continued elsewhere since (decision 5); a server-side store; starting values on a continue (they stay new conversations' only). No new transcript event, dump line or message number.

**Assumes:** `agents-option-memory` landed first and defined `agent-options.toml` (its decision 7) and `session-restore`'s "The agent options file"; this change adds the `[[conversations]]` table to it. If this change lands first, it takes that file's definition and requirement from `agents-option-memory` (which then adds `[[profiles]]`). `agents-option-flags` is unrelated except that `-o` with `-c`/`-r` stays a usage error, so a launch never brings both starting and kept values.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `KeptOption` (`{ id, name, value, shown }`), `AgentConversation::kept`, `AgentChoose::kept`, `MAX_KEPT_NAME` | wire, shared contract | `brindle-remote-protocol`, `remote-protocol/src/client.rs` (and `fuzz.rs`, `tests/transcripts.rs`) |
| Seeding `kept` and `brought`, `restores` for a brought conversation, the brought notice, the choose's refusals | pure | `brindle-remote-agent`, `acp/reduce/{restore, lifecycle, mod}.rs` |
| `brought` in the checkpoint | pure | `acp/checkpoint/state.rs` |
| The spawn's refusal past the bounds | pure | `server/core/policy.rs` (`agent_spawn_refusal`) |
| Handing the values to the session | shell (loop handler) | `server/core/{agents, sessions}.rs` |
| `ConversationValues` (the zone's record: `kept_from`), the `[[conversations]]` table and its bound | pure | `brindle`, `src/agent/model/options.rs` (record), `src/agent_options.rs` (table) |
| Recording from the zone, bringing on every fresh-log continue | shell (entities) | `src/agent/mod.rs`, `src/workspace.rs`, `src/agent/spawn.rs` (`continuing`), the choosing path (`src/agent/model/choosing.rs`'s choice, sent by `AgentZone::choose`) |

The ACP version is named nowhere outside `acp/v1/` (`ports R14`): the set-backs are the existing restore's. No crate reference or closed dependency list changes (`ports R1`, `R3`).

## Decisions

Each was **decided by the implementer, flagged** for review (the user was away; see `~/.cache/claude-tasks/brindle/agents-options/decisions.md`). **UX** marks the calls the user sees.

### 1. Where the values come from: Brindle's record per conversation (Q1; flagged)

- Brindle keeps, per host identity and conversation id, the values the conversation last had while its agent was ready, in `agent-options.toml`'s `[[conversations]]` (decision 6), and sends them with every continue into a new session (decision 3).
- *Why not the zone alone:* it covers a respawn while Brindle runs, but not a reboot, a restored tab, or a conversation chosen in the palette after its tab closed.
- *Why not the terminal server:* the case this change exists for is the server having lost the session (a reboot, a server stopped), and the server keeps nothing that outlives its sessions: their state is in the holders' checkpoints (`process R1`, `R2`). A per-endpoint store keyed by conversation would be the server's first file of its own, with its own upgrade rules, and would still lose what a reboot of a server that keeps its state in a runtime directory loses. Brindle already keeps a state file per machine.
- *Consequence:* only conversations shown by this Brindle bring values (decision 3), and the values are this machine's view (decision 5).

### 2. The wire: kept values on the continue, by id and exact value (Q2; flagged)

```rust
// remote-protocol/src/client.rs
pub struct KeptOption { pub id: String, pub name: String, pub value: OptionValue, pub shown: String }
pub struct AgentConversation { pub id: String, pub cwd: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub kept: Vec<KeptOption> }
pub struct AgentChoose { …, #[serde(default, skip_serializing_if = "Vec::is_empty")] pub kept: Vec<KeptOption> }
```

- On `AgentConversation`, the kept values can't be sent without a conversation to continue (`types R1`). `AGENT_CHOOSE`'s `conversation` is an `Option<String>` already on the wire, so `kept` sits beside it and a choice of a new conversation with values is refused (decision 7).
- `KeptOption` is the reducer's `KeptValue`, field for field: `KeptValue` becomes a re-export of it (its checkpoint form `to_value`/`from_value` moves to free functions in `restore.rs`), so the checkpoint, the wire and the record are one shape.
- *Why by id and exact value, unlike starting values:* the same agent continues its own conversation, so `resolve_kept`'s matching applies unchanged (`agents-option-restore` decision 7); the values came from that agent's options.
- *Alternative:* the server's own store (decision 1).
- **Versions that meet** (`process R4`–`R6`): none released speaks protocol 4. A development core from before this change ignores `kept` (no `deny_unknown_fields`), so the continue sets nothing back, as before; a development Brindle from before sends none. **Transcript tests:** a new `remote-protocol/tests/fixtures/client-agent-kept-values.hex` (a spawn continuing a conversation with two kept values, the start's events, the set-backs, ready) and a choose with kept values; none edited. `fuzz.rs` builds both with `kept`.

### 3. Which conversations (Q3; flagged)

- Every continue into a new session that Brindle makes for a conversation it holds a record of: a restored or open zone whose session the server lost (`spawn::continuing`), a conversation chosen in the conversations palette (in a new tab or a choosing zone), and `brindle agent -c`/`-r` (a choosing session's `AGENT_CHOOSE`).
- A conversation with no record (started by the agent's own CLI, or on another machine) brings nothing: the agent's own values stand, as today.
- `AGENT_RESTART` (Continue conversation in the same session) brings nothing: the server has the session's `kept` (`agents-option-restore`).

### 4. The server: seed `kept`, mark it brought, reuse the restore

- The session gets `kept` from the spawn's `conversation.kept` (`Agent::continuing`, `server/core/agents.rs`) or from the choose (`Step::choose_conversation`), and a new `AgentSession::brought: Option<String>`, the conversation's id, so `restores(session)` is also true when `brought` is `session` with `kept` not empty.
- `ready` for `Opened::Continued` then runs the existing restore: `restoring` from `kept`, `Applied::Restoring`, model first, `Compare::None` until `restored`, each miss and refusal as today. `brought` is cleared at the first `ready` (whichever way it was opened), after which `kept` is the conversation's as the server takes it.
- **The notice** (**UX**, flagged): while `brought` is set, a value set back reads `the conversation's NAME was set back to SHOWN, as Brindle last had it` (info), instead of `the agent didn't keep the conversation's NAME; …`. *Why:* the brought value may be older than the agent's (decision 5), so "didn't keep" could be false; the new text is true either way. Misses keep `Unkept`'s texts ("the conversation's NAME was SHOWN, but the agent no longer offers that …"), which are true for brought values too.
- `Applied` gains no variant: which text is a property of the session (`brought`), read where `said_set_back` builds the notice.
- **Starting values** still never apply to a continue: `ready` empties `starting` for `Opened::Continued` as before.

### 5. Staleness: accepted, and said (Q4; **UX**, flagged)

- A conversation continued elsewhere since (another machine, the agent's own CLI) may have newer values than this Brindle's record; the continue sets this Brindle's back over them, with decision 4's notice naming each.
- *Why accepted:* the only signal is the listed conversation's last-active time, which ACP gives as the agent's own text (`ListedConversation`), on the agent host's clock, against a record stamped on this machine's: comparing them would be wrong across hosts and absent for a restored tab, which continues by id without a list. The person sees each value set back and can change it.
- *Alternative:* bring only values the agent is known to forget (Claude's model, Codex's model and mode, from the captures): a table of agent behaviour in the client that rots with every agent release.

### 6. Brindle's record and the file

- **The rule** (`kept_from`, pure, in the zone's options model): each `Event::Options` while the transcript says `AgentState::Ready` and names a conversation replaces the record with each option's current value, as `{ id, name, value, shown }`; a select whose current value is none of its choices keeps the value recorded before; an empty list (the stop) changes nothing. This mirrors the server's `kept_values` rule (`agents-option-restore` decision 5), whose cases its unit tests reuse. *Why a mirror, not a shared function:* `kept_values` joins a `brindle_transcript` type to a `brindle_remote_protocol` one, and the shared crates can't reference each other; the rule is a dozen lines. *Alternative:* a new transcript event carrying the server's `kept`: one more event in every log for something only Brindle's file needs.
- **The table** (in `agent-options.toml`, `agents-option-memory` decision 7):

  ```toml
  [[conversations]]
  host = …                             # the host's recorded form, as recent-dirs.toml writes it
  id = "sess-1f2e"
  values = [ { id = "model", name = "Model", value = { kind = "choice", value = "sonnet" }, shown = "Sonnet" } ]
  ```

  At most 128 conversations, the least recently changed dropped; at most 32 values each (`MAX_OPTIONS`). An entry whose host or values can't be read is left out (`session-restore`'s "An agent options file that can't be used"). A Brindle that only knows `[[profiles]]` keeps this table as read.
- **Writes**: recorded changes are coalesced and written by the instance within a few seconds and at quit, off the UI thread, as the file's other table. A zone's options change only on the agent's answers, so writes are rare.
- **Bringing:** the workspace looks the record up by the zone's host and the conversation id when it builds the continue (`spawn::continuing`, or the choose), and puts it in `kept`.

### 7. Bounds and refusals (`railway R1`, `R5`, `R10`)

- `KeptOption`: id and value at most `MAX_STARTING_TEXT` (1 KiB), name and shown at most `MAX_KEPT_NAME` (256, the reducer's `MAX_OPTION_NAME`, which bounds every held option's name), no control characters, id not empty; at most `MAX_STARTING_OPTIONS` (32) per continue.
- **A spawn** past a bound is refused by `policy::agent_spawn_refusal` (pure) with an error naming it, before anything starts, as starting values are.
- **A choose** past a bound, or with `kept` and no `conversation`, is refused by `Step::choose_conversation` with a new `Refused` variant (`KeptTooLarge { what, len }`, `KeptWithoutConversation`), the session left choosing, as an over-long conversation id is refused today.
- Brindle's record never exceeds them: it is built from options the server bounded.

### 8. Restarts, crashes and upgrades (`process R1`–`R3`, `R12`)

- **The checkpoint (format 2, amended):** `brought`, a string field written only while set (left out when `None`); `kept` and `restoring` as today. A core restart before the agent answers the continue adopts `kept` and `brought`, so the answer sets back as if nothing happened; mid-restore, the existing adoption applies.
- **A Brindle crash** loses at most the last coalesced record write; the session's own `kept` is the server's.
- **An upgrade** reads format 2: a state from before this change has no `brought` and reads as a continue in its own log.

### 9. Design system

| Part | Follows | Difference | Kind |
| --- | --- | --- | --- |
| The info notice "the conversation's Model was set back to Sonnet, as Brindle last had it" | AI Elements' Chat marker with `Marker::icon` (approved gap G4, `ui/README.md`), https://ui.shadcn.com/docs/ai-elements, as `agents-option-restore`'s notices | new words only | none |
| The footer's options and the agent starting while values are set back | as built | none | none |

No new part and no gap to approve.

## Chosen in implementation

Small choices the design left open, made while applying it:

- **One bound check:** `acp/reduce/restore.rs`'s `brought_refusal(kept) -> Option<&'static str>` (pure) holds decision 7's bounds; `policy::agent_spawn_refusal` (after the command) and `choose_conversation` both call it, so the spawn's and the choice's texts are one: `a conversation brings at most 32 values`, `a brought value needs an option id`, `a brought value's option id or value is over 1 KiB`, `a brought value's name is over 256 bytes`, and `a brought value holds a control character`.
- **The choice's refusals:** `Refused::KeptTooLarge { why }` carries that text, rather than decision 7's `{ what, len }`, since an empty id or a control character has no length to name; `Refused::KeptWithoutConversation` reads `values belong to a continued conversation, and a new one was chosen`. An over-long conversation id is refused first, as before.
- **A choice bringing nothing** leaves the session's `kept` as it was (rather than emptying it), so it can't drop values the server took for the same conversation.
- **Where `brought` is cleared:** in `become_ready` (the one door to ready, so after the set-backs are said) and when a new conversation opens; an agent that exits mid-restore keeps it, and the next continue's notices still say the values are Brindle's.
- **The session's builder:** `AgentSession::bringing(conversation, kept)`, which `Agent::continuing` calls with `SPAWN_AGENT`'s `conversation.kept`.
- **The file's host key:** an entry writes its host as `remote = { … }` (left out for this machine), the key `recent-dirs.toml` writes and the one `RecordedRemote` reads, rather than decision 6's `host`; each value, and the remote, is one inline table on its line.
- **What the zone records:** the zone's options part `ConversationValues` keeps its own last record and emits `Absorbed::conversation_values` only when the values differ from it; a select's invalid value takes the earlier value from that record alone (never from the file). An empty list (the stop's, or a zone whose options are all unreadable) is never recorded, so the record stands.
- **Bounds on both sides:** the app records and reads only values within the protocol's bounds (`bringable`: id and value at most 1 KiB, name at most 256 bytes, no control characters), at most 32 an entry, so a hand-edited file can't make the server refuse the continue. A `conversations` key that isn't a list of tables is ignored and replaced on the next write.
- **The lookups:** `AgentOptionsStore::brought(host, id)` is read where the continue is built: `Agent::respawn` and `continue_listed`, `Agent::choose`, and the conversations palette when it builds `NewAgent::Continuing` (which now carries `kept`, so `Agent::spawn_continuing` takes it). A fork's continue looks it up too; a fork's id is new, so it brings none.
- **`AgentOptionsLoad::Read` holds a `Box<Remembered>`**: the second table made the variant large enough for clippy's `large_enum_variant`.

## Risks / Trade-offs

- [A stale record overrides newer values set elsewhere] → decision 5: each set-back is said, and the person changes it back.
- [A record grows without a tab to clean it] → bounded at 128 conversations.
- [The client's rule drifts from the server's] → the same unit cases on both sides, and the server still keeps its own `kept` once the conversation is open.
- [A conversation id reused across agents on one host] → ids are the agent's, unique in practice; a wrong match sets values the agent doesn't offer, which are misses with notices.

## Migration Plan

Nothing to migrate: the wire fields and the checkpoint field are optional, and the table is new. Rollback is reverting; a development core from before ignores `kept`.

## Open Questions

None that changes the specs or the tasks.
