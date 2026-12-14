# Design

## Context

See proposal.md for why. Written 2026-12-11 against `main` at `2ae31a54`, while the user was away, with every open question decided as recommended. The user answered them on 2026-12-13 ("Open questions for the user", and `decisions.md` beside this file): every answer is the recommendation but questions 6 and 9, which approve gap G24, so archive and rename are a context menu on a conversations-palette row (decision 11) rather than palette actions. The captures R1–R6 were made on 2026-12-11 ("Capture results"), and the decisions below follow them where they differ from the AIR docs.

This design rests on:

- **The AIR docs**, read 2026-12-11 from both main branches:
  - claude-agent-acp (`docs/air-extensions.md`, "Session index", "Session fork point", "Session rewind"):
    - `sessionIndex` is declared by the client. The agent then lists `sessionIndex`, `sessionBatchGet`, `sessionArchive`, `sessionRename`, `sessionListSubscribe` and `sessionWorktrees` in its `initialize` answer's `_meta.jetbrains.air.capabilities`, on v1 and v2.
    - `session/list` takes `_meta.jetbrains.air.list {limit, includeWorktrees, archived}`: `limit` defaults to 50, clamped to 200; `archived` is `"unarchived"` (default), `"archived"` or `"all"`. Rows are ordered by last prompt, then id. Each row's `_meta.jetbrains.air` always holds `archived`, and, when known, `lastPromptAt`, `model`, `forkedFrom`, `agentWorktree`, `state` (`running`, `idle`, `requires_action`, `error`) and `lastTurnEndedAt`, plus `cost` for a session this connection ran.
    - `_session/rename {sessionId, title}` and `_session/archive`/`_session/unarchive {sessionId}` answer `{}`. Both work on a session that isn't loaded, are idempotent, and answer `-32002` for an unknown one. Archiving a session loaded on this connection cancels its turn and closes it. The archive state is the `[archived] ` title prefix.
    - `sessionRewind` is declared by the client, ACP v1 only. Each `cursor_update` then carries `{fork, rewind}` capabilities, except a cursor before the newest compaction.
    - `_session/rewind {sessionId, cursorId}` answers `{rewound: true}` or `{rewound: false, reason}`, the reason one of `busy`, `backgroundWork`, `beforeCompaction`, `providerRefused` or `persistFailed`. A cursor it doesn't hold is `-32602`; an unknown session `-32002`. No file is reverted, and the first user message has no cursor.
    - `session/fork` takes a `cursorId` (rejecting one from a rewound part), or AIR's `fork` record naming an agent message. The fork runs once answered.
    - `session/delete` deletes for good for a `sessionIndex` client.
  - codex-acp (`docs/air-extensions.md`, the same sections; `docs/session-cursors.md`):
    - The same index, with its own differences. `limit` is clamped to 100. A row's `state` is set only for a thread this adapter loaded, and adds `reviewing`. There is no `cost`.
    - Rename of an archived thread fails (`-32600`, `data.reason: "archived"`). `session/load` and `session/resume` of an archived thread fail. Unarchive moves `updatedAt`.
    - Rewind's reasons are `busy`, `backgroundWork` and `providerRefused`.
    - ACP v1 clients get cursors only when they declare `clientCapabilities.session.cursors`. A cursor `before:<turnId>` sits before each turn but the first that starts with a visible user message. Live v1 cursors are anchored `after` the last entity the client holds; replayed ones `before` the user message. An end cursor `after:<turnId>` is announced too.
    - `session/fork` takes a `cursorId` or none ("the latest history it can copy").
- **ACP's session cursors RFD** (unstable; schema crate 1.22.0 behind `unstable_session_cursors` and `unstable_session_fork`, which Brindle doesn't enable):
  - `cursor_update {cursorId, capabilities?, anchor?, _meta?}`. `capabilities` omitted keeps the earlier ones, `null` clears them, and an object replaces them. `anchor` is required on a cursor's first update and never changes.
  - An anchor is `{type, <id>, position}`. `type` is one of `user_message`, `agent_message`, `agent_thought`, `session_message`, `tool_call` or `compaction`, naming a `messageId`, `toolCallId` or `compactionId`. `position` is `before` or `after`; any other value can't be placed.
  - `session/fork {sessionId, cwd, mcpServers, cursorId?}` answers a new `sessionId`.
- **Brindle today** (`main` at `2ae31a54`):
  - `acp/v1/encode.rs` declares AIR `["diffPatch","sessionFailure","recommendedValue","loadReplayEnd"]`, `session.compaction` and `session.promptSuggestions`. `prompt_suggestions_update` is read by hand from the raw JSON (`agents-air-extensions` decision 8).
  - `acp/v1/decode.rs` reads `user_message_chunk` and `agent_message_chunk` through the schema crate's `ContentChunk`, keeping only the content. Tool calls keep their `call` id, and compactions their `compaction` id.
  - `Entry::User { text, attachments }`. `Conversation { id, cwd, continuation, title, usage, retitle, details }`. `Event::Cleared { through }` cuts a log's head (`agents-clear-rename`).
  - `AGENT_LIST`/`AGENT_CONVERSATIONS` list one directory, at most 256 rows a reply (`agents-session-list`). The palette shows rows as `title  ago · open` (`src/agent/conversations.rs`, `PaletteRow.detail`), with "More…" as its last row.
  - `/rename` routes (`agents-clear-rename` decision 7): `Title` through `AGENT_SET_TITLE`, or `AgentCommand`.
  - `brindle-ui`'s `Message` has always-shown footer actions, following the reference's `MessageActions` (`ui/src/components/message.rs`).
  - Client message numbers run to `AGENT_CLEAR` 69 and core numbers to `DIRS` 47. `WELCOME` has `find_files`, `find_dirs` and `clear`.
- **`main` since** (checked 2026-12-13 at `95f078ad`): `agents-form-elicitation` took client `AGENT_REPLY` 77, and `agents-usage-ledger` client `USAGE` 78 and core `USAGE_LEDGER` 49, each numbered past this change's claim, which `remote-protocol`'s constants name (client 70 to 76 for the designed changes, core 48 for this one). `WELCOME` gained `usage`. Client 70–73 and core 48 are still free, and this change keeps them (decision 13).
- **The captures** (`remote-agent/tests/fixtures/acp/*-air-{cursors,rewind,fork,index,others}*.log`, "Capture results" below) hold this traffic from claude-agent-acp 0.117.1, codex-acp 2.14.0, Copilot 1.0.124 and Antigravity 1.5.27. Before them no fixture held a `cursor_update`, a `session/fork`, a `_session/*` request or a `session/list` with the index.

## Goals / Non-Goals

**Goals:**
- Rewind and fork a conversation at a user message with either adapter. Fork a whole conversation with any agent that offers `session/fork`.
- Keep Brindle's log the agent's conversation: a rewind cuts both.
- Say every refusal on the zone it belongs to, in words a person reads (`railway R6`).
- Show and tidy the conversations an agent indexes (state, archived, rename) without keeping a list on the server.
- Every decision is a pure function or a GPUI-free model with unit tests. The reducer stays pure (`fcis R1`–`R3`).

**Non-Goals:**
- `_session/list/subscribe` and `_session/batch_get` (decision 9).
- AIR's `fork` record by agent message id (decision 5).
- `includeWorktrees`: Brindle lists one directory (the user's rule, `agents-session-list`).
- Deleting (`session/delete`); `sessionWriterGuard`; `sessionTranscriptText`.
- Showing `cost`, `model`, `forkedFrom` or `agentWorktree` (decision 11).
- ACP v2's forms: `agents-acp-v2` maps v2 cursors and fork onto the points and requests added here.
- Rewind or fork while a turn runs.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `Point`, `PointUse`, `Entry::User.point`, `Conversation.fork`, `Event::{Pointed, Rewound}`; fold, page, replay, encodings, fuzz | pure, shared contract | `brindle-transcript` (`event.rs`, `fold.rs`, `page.rs`, `fuzz.rs`) |
| `AGENT_REWIND` 70, `AGENT_FORK` 71, `AGENT_ARCHIVE` 72, `AGENT_RENAME` 73, `AGENT_FORKED` 48; `AgentList.archived`, `AgentConversations.index`, `ListedConversation.{archived, state, prompted}`, `Welcome::manage`; `RowState` | codec, shared contract | `brindle-remote-protocol` (`client.rs`) |
| The agent's AIR capabilities read from `initialize`; a list row's AIR record; `RewindAnswer` | pure, whole module | `brindle-remote-agent`, `acp/air.rs` |
| `cursor_update`, a chunk's `messageId` (by hand from the raw JSON); `session/fork`, `_session/rewind`, `_session/archive`, `_session/unarchive`, `_session/rename`; `session/list`'s `_meta`; `sessionCapabilities.fork` | decoder and encoder | `acp/v1/decode.rs`, `acp/v1/encode.rs` |
| `forms::{Cursor, Anchor, Listed.index}`, `Request::{Rewind, Fork, Archive, Rename}`, `Initialized.{air, forks}` | forms | `acp/forms.rs`, `acp/dialect.rs` |
| Placing cursors; the anchors map; rewind, fork, archive and rename steps and refusals; `Purpose::{Rewind, Fork, Archive, Rename}` | pure (the reducer) | `acp/reduce/` (new `cursors.rs`, `rewind.rs`, `fork.rs`; `list.rs`, `rename.rs`), `acp/rpc.rs` |
| Bounds of cursor ids and points | pure | `acp/limits.rs` |
| The anchors map and a rewind out, in the checkpoint | pure | `acp/checkpoint/state.rs` |
| The four requests' handlers, `AGENT_FORKED` on the asking client's connection | shell (core loop handler) | `remote-agent/src/server/core/` (the agent request handlers), `policy.rs` |
| The fake agent's cursors, fork, rewind and index | test support | `remote-agent/src/fake_acp/` |
| Which user entries show Rewind and Fork; the rewind confirmation's words; a refusal's words; the restored draft; the palette's state words, archived stage and row menu items; `rename_target`, `archive_plan` | pure, GPUI-free model | `brindle`: `src/agent/model/` (new `points.rs`), `src/agent/conversations.rs`, `src/agent/commands.rs` |
| The message actions, the confirmation, the palettes, the row menu, the requests | shell (entities) | `src/agent/view.rs`, `src/agent/mod.rs`, `src/workspace/conversations.rs`, `src/zone_view.rs`, `src/actions.rs`, `src/remote/` |
| Icons `undo-2`, `git-fork`; a Command item's Context Menu (G24) | component | `brindle-ui` (`icon.rs`, `components/command.rs` with `components/context_menu.rs`), if missing |

No crate reference changes (`ports R1`–`R3`). ACP names stay in `acp/v1/` and `acp/air.rs` (`ports R14`). Wire envelopes stay in `src/server/client` (`types R9`). No platform code (`ports R4`, `R5`). `acp/air.rs` is already a whole pure module; the new `acp/reduce/` files are reducer code, which is pure.

## Decisions

### 1. What Brindle declares

`initialize` changes in two places:
- The AIR capabilities become `["diffPatch","sessionFailure","recommendedValue","loadReplayEnd","planContentDelta","sessionIndex","sessionRewind"]`.
- `clientCapabilities.session` gains `"cursors": {}`.

The line stays one hand-written constant with its bytes pinned by a test. `agents-air-codex` landed first with `planContentDelta`, which stays, before the two new names. *Chosen in implementation:* `clientCapabilities.session` became a second constant, `SESSION`, beside `AIR`, both pinned byte for byte.

What each one changes for every Claude and Codex user, whether or not they rewind or archive:
- **`sessionIndex`:** `session/list` answers in pages (Claude 50, Codex 50 by default) ordered by last prompt, with AIR row records. The palette's "More…" row already pages. Claude's list without the index came as one answer of up to 188 conversations (`agents-session-list` decision 15), so a user now presses More… where they scrolled before. Brindle sends `limit: 100` (decision 8), which both adapters accept.
- **`sessionIndex` and `session/delete`:** Claude's delete now deletes for good. Brindle never sends it (decision 12).
- **`sessionRewind` and `session.cursors`:** the agent sends `cursor_update`s. Before this change Brindle's decoder dropped an update kind it didn't know; now it reads them (decision 3). Both adapters need `session.cursors`: Claude sends no `cursor_update` without it, live or replayed, even with `sessionRewind` declared (capture `-cursors-nocursors`).
- Copilot and Antigravity ignore all three, as ACP requires of unknown capabilities: both start, answer and list, and send no `cursor_update` (capture R6).

*Rejected:* declaring per profile or per agent (`agents-air-extensions` decision 1, the user's). *Rejected:* enabling the schema crate's `unstable_session_cursors` and `unstable_session_fork`: an unstable type that changes shape would break the build of a pinned crate. Brindle reads the few fields it needs by hand from the raw JSON, as it reads `prompt_suggestions_update`, and replaces that with the crate's types when they stabilise.

### 2. Reading the agent's declaration

`Initialized` gains `air: AgentAir { index: bool, archive: bool, rename: bool, rewind: bool }`. It is read by `acp/air.rs`'s `agent_capabilities(meta)` from the answer's own `_meta.jetbrains.air.capabilities` (the result's `_meta`, beside `agentCapabilities`, not inside it), an array of strings, at namespace version 1 (`sessionIndex`, `sessionArchive`, `sessionRename`, `sessionRewind`). `Initialized` also gains `forks: bool` from `agentCapabilities.sessionCapabilities.fork`.

What the captured agents declare: Claude and Codex all four and `fork`; Antigravity `fork` and no AIR (so it forks whole conversations only, having no cursors); Copilot neither.

Anything else reads as all false: no namespace, another version, or a malformed list (`railway R5`). `archive` and `rename` count only with `index`, as both docs say. Both are kept on the session beside `lists` and in its checkpoint; an older checkpoint reads them as false.

*Chosen in implementation (task 2.3):* `AgentAir` lives in `acp/air.rs` beside its reader, which returns it whole rather than an `AirRecord`, since every unread case reads as all false. `forks` is read by hand from the raw answer, as `title` is, since the schema crate's `fork` is behind `unstable_session_fork`; anything but an object is false. The list row's record is `Listed.air: ListRow { archived, state, prompted }` (the table's `Listed.index` read as this); `AgentConversations.index` comes from the session's `air.index`, not from a page. `RewindRefusal::Other` keeps an unknown reason cut at `FIELD_LIMIT` at a character, cleaned by the reducer as other strings are; an empty reason reads as unreadable.

`forks` reaches clients as `Conversation.fork: bool` (omitted when false), as `retitle` does. `air.index` reaches them on `AGENT_CONVERSATIONS` (decision 8). `air.rewind` is not sent: a point's own uses say what it allows.

### 3. Cursors become points on user entries (`types R1`, `R6`)

Brindle keeps a cursor only when it sits right before a user message. That is the one place its two actions act: "rewind to here" removes that message and what follows, and "fork from here" copies what came before it. Every other cursor (an end cursor, a cursor mid-turn, one Brindle can't place) is ignored.

```rust
// brindle-transcript
pub struct Point { pub cursor: String, pub uses: PointUse }   // cursor ≤ FIELD_LIMIT, no control characters
pub enum PointUse { Fork, Rewind, ForkAndRewind }              // a cursor allowing neither is no point
Entry::User { text, attachments, point: Option<Point> }        // omitted when None
Event::Pointed { id: EntryId, point: Option<Point> }           // `{"event":"pointed","id":N,"point":{…}}`
```

`PointUse` rules out a point that allows nothing. A capabilities update that clears both removes the point (`Pointed { point: None }`).

*Chosen in implementation:* `Pointed` names its entry `id`, as every other event that changes one entry does (`appended`, `cited`, `revised`), and is tagged `event` like them. A `Pointed` for an entry that isn't a user message is a fold error (`NotAUserMessage`), one for an entry the log doesn't hold is `UnknownEntry`, and either changes nothing. A replay carries a point in its user entry's `added`, so it has no `pointed`.

**Anchors.** The reducer keeps `anchors`, the ACP entity ids of the log's entries (`messageId` of user, agent and thought entries, read by hand from each chunk's raw JSON; a tool call's `call`; a compaction's `compaction`), as a bounded map from id to `EntryId`. It is trimmed with the log and checkpointed with the reducer state. It isn't in the transcript, since no client reads it. A chunk run keeps its first chunk's `messageId`; a later chunk with another id in the same run maps that id to the same entry.

**Placement** (pure, `acp/reduce/cursors.rs`, `place(anchor, log, anchors) -> Option<EntryId>`):
- `before` a user message whose entry the map holds → that user entry.
- `after` any held entity E → the first user entry after E, provided no entry the map holds lies between E and it. This is the live v1 case: the agent anchors a prompt's cursor after the last entity Brindle holds, and Brindle added the prompt's user entry itself. Entries the map doesn't hold (notices, the rewind notice, a chunk without a `messageId` such as Claude's "Remote Control connected" text) don't count as between.
- Anything else → `None`, and the cursor is ignored. That covers an unknown id, another position, `before` an entity that isn't a user message, `after` an entity with an identified entry before the next user entry, and `after` an entity with no user entry after it yet. Placement is tried once, on the cursor's first update; an unplaced cursor isn't kept for later.

**What the captures send** (R1, R2):
- *Live*, both adapters anchor every cursor `after` the last agent message, and no prompt is echoed as a `user_message_chunk`. At a turn's end comes its end cursor (`after:…`, fork only); after the next prompt is sent, that prompt's `before:…` cursor (fork and rewind) with the same anchor. The end cursor finds no user entry after its anchor yet, so it is ignored; the prompt's cursor lands on the user entry Brindle added. The first prompt has no cursor.
- *After a compaction*, Claude anchors the next cursors `after` the compaction (`{"type":"compaction","compactionId":…}`), whose id the compaction entry holds.
- *Replayed*, both send each user message with a `messageId`, and each `before:` cursor right after its user message, anchored `before` it; the end cursor is anchored `after` the last agent message and is ignored. A cursor's id is the same live and replayed.
- *After a rewind*, neither adapter sends a `cursor_update` or a replay. The next prompt's cursor is anchored after the last agent message before the cut, which the map still holds, with only the rewind notice between: the `after` rule places it.
- Seen: anchors `agent_message`/`after`, `user_message`/`before` and `compaction`/`after`; capabilities always an object (`{"fork":{}}` or `{"fork":{},"rewind":{}}`), never omitted or `null`; no cursor `_meta`; no `agent_thought_chunk` with a `messageId`. The other forms are read as the RFD gives them, with hand-written tests.
- *Chosen in implementation (task 2.2).* The forms are `forms::Cursor { id, anchor: Option<Anchor>, uses: Patch<CursorUses> }`, `Anchor { kind: AnchorKind, id, position: Position }` and `CursorUses { fork, rewind }`; each chunk variant carries `message: Option<String>`. A cursor id, an anchor's id and a `messageId` are kept only whole: non-empty, at most `MAX_CURSOR_ID` bytes, no control character, since a cut id would name another entity. A `cursor_update` without such an id, or with capabilities that are neither an object, `null` nor left out, is `Update::Ignored`. A capability counts when its value is an object, as the RFD's `{"fork":{}}` has it. An anchor that can't be placed (another type or position, the type's id field missing or unreadable) reads as no anchor, so the reducer's placement sees "no anchor" and ignores the cursor on its first update. Until task 3.1 the reducer drops `Update::Cursor` and the `message` fields.

**Updates.** A cursor's first update places it; later updates of the same `cursorId` change its uses and keep its place (ACP: the anchor never changes). The reducer keeps `cursors: map cursorId → EntryId` beside `anchors` for that, bounded the same way. When a second cursor is placed on an entry that already has a point, the newer replaces it, as codex-acp asks ("the client uses the latest"). A cursor the agent drops after a rewind is removed with its entry (decision 4).

**Replays.** A shown replay (a fresh log) places its cursors as they come, since its user entries carry their `messageId`s. A muted replay's cursors are counted like its other updates and not applied (*changed by the captures*; the design first placed them): its entries aren't added, so the map holds none of the replayed ids, and the kept log already holds the points its live cursors made, under the same cursor ids. A cursor whose entry was trimmed from the log is ignored.

**Shown** (decision 10): a user entry with a point offers Rewind when its uses include `Rewind` and the agent declared `sessionRewind` and is on ACP v1, and Fork when they include `Fork` and the conversation has `fork`.

*Rejected:* keeping every cursor in the transcript with its raw anchor and placing it in the client. The client would need ACP's anchor forms, which belong to the server's ACP seam (`ports R14`).

### 4. Rewind (`AGENT_REWIND`, `_session/rewind`)

**Request.** `AGENT_REWIND { req, session, entry }` → `OK` once the agent has rewound (after the cut's events), or `ERROR` with why. The reply waits for the agent's answer, as `AGENT_LIST`'s does, so a refusal rides on it. Only the attached client may send it, as `AGENT_RETRY`.

**Refused before sending** (`Refused`, each in words):
- the agent isn't ready;
- a turn runs, or a prompt waits in the slot: "stop the agent's turn first";
- another rewind, clear or fork is out;
- the entry has no point that allows rewind: "this message can't be rewound to";
- the agent didn't declare `sessionRewind`.

Brindle never cancels a turn to rewind (the adapters' `busy`). The action isn't offered while a turn runs (decision 10).

**Sending.** `Request::Rewind { session, cursor }` writes `_session/rewind {sessionId, cursorId}` with `Purpose::Rewind { req, entry }`. The phase stays `Ready` with `rewinding: Some(entry)`. Prompts sent meanwhile are queued, as during a clear, and go out after the answer.

**The answer** (`acp/air.rs`'s `rewind_answer(value) -> RewindAnswer`, pure):

```rust
enum RewindAnswer { Rewound, Refused(RewindRefusal) }
enum RewindRefusal { Busy, BackgroundWork, BeforeCompaction, ProviderRefused, PersistFailed, Other { reason: String } }
```

`Other` keeps an unknown reason, at most `FIELD_LIMIT` long, so a newer adapter's reason is still shown. An answer that is neither shape reads as `Refused(Other { reason: "the agent's answer couldn't be read" })`, never as a rewind.

- **`Rewound`** → `Event::Rewound { from: entry }`, then a notice entry: "Rewound the conversation. Files the removed turns changed weren't changed back." Folding `Rewound` drops `from` and every later entry, their points, and the anchors and cursors that name them. It keeps the plans (both adapters keep the task list), the conversation, its options and commands, and the usage (the agent's next `usage_update` corrects it). A page never reaches past the cut. A replay after it has no `rewound`, because the kept log is already cut.
  - *Fold details (chosen in implementation).* The next entry takes `from`'s id, so a replay rebuilds the cut log with no mark of the cut. A `Rewound` from at or past the next id, or from before the log's first kept entry (cleared or trimmed), is a fold error that changes nothing. On a paged copy, a cut below the window moves the window to `from` with fewer entries left to fetch, and drops it when none are left. The predicted prompt is cleared too, since it predicted a turn the cut removed. On the client, `Rewound` resets the zone, as `Cleared` does, and `Pointed` redraws its entry.
- **`Refused(r)`** → nothing is cut, and the refusal is answered on the client's request as `ERROR` with its words:

  | Refusal | Words |
  | --- | --- |
  | `Busy` | "the agent is busy; try again once it's idle" |
  | `BackgroundWork` | "background work is running, and rewinding would stop it" |
  | `BeforeCompaction` | "this message is before the conversation was compacted" |
  | `ProviderRefused` | "the agent refused to rewind; the conversation is as it was" |
  | `PersistFailed` | "the agent couldn't save the rewind; the conversation is as it was" |
  | `Other { reason }` | "the agent didn't rewind: REASON" |

- **A JSON-RPC error** (`-32602` for a cursor the agent no longer holds, `-32002`, an internal error) → no cut. A notice in the log gives the agent's words (`error_words`, decision 11), and the client gets `ERROR` with them. For `-32602` the point is also removed (`Pointed { point: None }`), since the agent says it no longer holds that cursor. Both adapters answer `-32602` with `data.cursorId` for a made-up cursor and for the cursor just rewound to (R2).

What the captures show (R2): idle, both answer `{"rewound": true}`; Claude then sends `config_option_update`, its "Remote Control connected" chunk and `available_commands_update`, Codex a `session_info_update`, which the reducer takes as usual. `busy`, `backgroundWork` (Claude's background Bash, Codex's background terminal) and Claude's `beforeCompaction` come as `{"rewound": false, "reason": …}`. **Claude doesn't take back `rewind` from cursors before a compaction** (no `cursor_update` follows `/compact`), so such a message keeps offering Rewind and the agent refuses it as `beforeCompaction`, in the words above. Brindle doesn't guess which points a compaction voids: the agent's refusal is exact, and the AIR docs leave Codex's rule open.
- **`authRequired`** (Claude's sign-in case) → the login flow, as for a prompt.

**The rewound text** (client, decision 10): when the asking zone's prompt input is empty, it gets the removed user entry's text, so the person can edit and send it again. Attachments aren't restored, because the cut drops the entry that referred to their kept files.

*Rejected:* not cutting Brindle's log. The zone would show turns the agent no longer has, and a later prompt would read as following them.

### 5. Fork (`AGENT_FORK`, `session/fork`)

**Request.** `AGENT_FORK { req, session, entry? }`: with `entry`, before that user message; without, the whole conversation. It is refused, in words, when:
- the agent isn't ready;
- a turn runs, or a rewind, clear or fork is out;
- the conversation has no `fork`;
- `entry` has no point that allows fork.

**Sending.** `session/fork {sessionId, cwd, mcpServers: [], cursorId?}`, with `Purpose::Fork { req }`. A whole fork leaves `cursorId` out (Antigravity also took `null`).
- With an answer whose `sessionId` is a bounded id, the server sends `session/close` for the new session on this connection (every captured agent advertises `close`, `agents-clear-rename`; Claude, Codex and Antigravity answer the fork's close with `{}`, R3) so this agent stops holding it. It then answers the client `AGENT_FORKED { req, session, conversation: { id, cwd } }`. The answer's other fields (modes, models, options) are not read.
- An error or an unreadable answer is `ERROR` with the agent's words (`error_words`), or "the agent's answer couldn't be read".

The source conversation is untouched: no event, no phase change. Claude sends the new session `session_info_update` (its title `TITLE (fork)`), `available_commands_update` and its "Remote Control connected" chunk around its answer; Codex and Antigravity send it nothing. The reducer already drops a `Ready` session's updates for another session id, so none of them reaches the source's log; a test pins that with R3's capture.

A fork before a message replays, when the new zone loads it, the messages before that one and an end cursor (R3): its zone shows them without points, and its first new prompt gets a point as any prompt does.

**Opening** (client). `AGENT_FORKED` opens the new conversation as a chosen conversation opens (`agents-session-list` decision 5, `open_plan`). From the zone that asked, whose agent runs, that is `Ask`: Split Right, Split Down or New Tab. The new zone continues the fork with `SPAWN_AGENT { conversation }` in a new agent process (`agents-session-recovery`). Escape at the question leaves the fork unopened, and a notice on the zone says it is under Agent Conversations….

*Rejected:* AIR's `fork` record by agent message id. It places a fork after an agent message, which needs Brindle to keep and send agent message ids. Cursors give the place for both adapters with one mechanism, and are ACP's own form. *Rejected:* running the fork on the source agent's process. One process serves one Brindle session (`agents-clear-rename` decision 1), and the fork needs a zone of its own.

### 6. Archive and unarchive (`AGENT_ARCHIVE`)

`AGENT_ARCHIVE { req, session, conversation, archived: bool }` → `OK` once the agent answers `{}`, or `ERROR`. It is sent to the lister's session (`lister_plan`, a ready zone of the profile or a chooser), and writes `_session/archive` or `_session/unarchive {sessionId}`.

It is refused when:
- the agent's `air.archive` is false: "the agent can't archive conversations";
- the agent isn't ready or choosing;
- `conversation` is the session's own conversation: "close its zone first" (decision 7);
- another archive or rename is out on the session.

The agent's error is given in its words (`error_words`): Codex's `thread_active_writer`, and `-32002` ("Session not found: ID", with `data.sessionId`, from both adapters, R4).

The client never sends one for a conversation a zone shows (decision 7). Brindle sends no `session/delete`, ever (decision 12).

### 7. Rename of a listed conversation (`AGENT_RENAME`), and conversations open in a zone

`AGENT_RENAME { req, session, conversation, title }` writes `_session/rename {sessionId, title}` through the lister's session. The title is cleaned as `session_title` cleans one. It is refused when:
- the agent's `air.rename` is false;
- the title cleans to nothing;
- `conversation` is the session's own: that goes by `AGENT_SET_TITLE`;
- another archive or rename is out.

Renaming an archived conversation differs by adapter (R4): **Claude renames it**, and Codex refuses (`-32600`, `data.reason: "archived"`), given as "an archived conversation can't be renamed". The row menu offers Rename… on the archived stage too, as the user approved it (decision 11), so a Claude user can rename there and a Codex user reads the refusal.

**Open in a zone** (pure, `rename_target(id, zones) -> RenameTarget::{Zone(ZoneId), Listed}`): a conversation a zone shows (the "open" mark's rule) is renamed through that zone, by its `/rename` route (`agents-clear-rename` decision 7). The tab's manual title and the agent's title then stay in step. `archive_plan` refuses archiving such a row: "close its zone first", on the notice line, sending nothing (the user's answer to question 7). Archiving through the zone's own agent would close the zone's session under it (Claude's and Codex's archive closes a loaded session).

### 8. The list with the index (`AGENT_LIST`, `AGENT_CONVERSATIONS`)

- **The request.** `AgentList` gains `archived: bool` (omitted when false). When the agent's `air.index` is set, `session/list` carries `_meta.jetbrains.air.list {limit: 100, archived: "unarchived" | "archived"}`. *Chosen in implementation (task 2.4):* `Request::List` gains `index: Option<ListStage>`, `ListStage { Unarchived, Archived }`, `None` for an agent without the index; the `_meta` goes after `cwd` and before `cursor`, as the captures sent it. Until task 3.6 the reducer sends `None`. Brindle never sends `"all"` or `includeWorktrees`. An agent without the index gets today's request, and an `archived` list is refused "the agent can't list archived conversations".
- **The reply.** `AgentConversations` gains `index: bool` (the agent serves the index; omitted when false). Each `ListedConversation` gains optional fields, each omitted when unknown:
  - `archived: bool`, omitted when false;
  - `state: RowState`, with `RowState { Running, Idle, NeedsInput, Reviewing, Failed }` from `running`, `idle`, `requires_action`, `reviewing` and `error`. An unknown value is left out;
  - `prompted`, the row's `lastPromptAt` as text bounded as `updated` is.
  - Rows are read through `acp/air.rs`'s `list_row(meta)` at namespace version 1. A row whose record can't be read keeps its standard fields.
- **Not carried:** `cost`, `model`, `forkedFrom`, `lastTurnEndedAt` and `agentWorktree`. Nothing shows them (decision 11, `types R12`).
- The directory filter and the 256-row bound are unchanged. The order is the agent's.
- **What the captures list** (R4):
  - Both page with `limit` and an opaque `nextCursor` (Codex's starts `air-list:`); an empty page is `{"sessions": []}` from Claude and adds `"nextCursor": null` from Codex, which reads as no next page.
  - Both cursors carry the directory in base64, so a cursor grows with the path: a 4096-byte path, escaped in JSON, makes one of about 11 KiB. `MAX_CURSOR` (1024 bytes, `agents-session-list`) would drop the next page of a deep directory, so it becomes 16 KiB.
  - Claude's rows hold `archived`, `lastPromptAt`, `model`, `state` (`running` while another process runs the conversation, else `idle`), `lastTurnEndedAt`, and `cost` only for a conversation this connection ran. **Codex's rows have no `state`**, even while another process runs the thread: its rows never show a state word.
  - `lastPromptAt` comes with milliseconds (`2026-12-11T23:58:32.697Z`, Codex's always `.000Z`).
  - An archived row's title has no `[archived] ` prefix, and unarchiving moves Codex's `updatedAt`.
  - With `sessionIndex` declared, a `session/list` without `_meta` also gets AIR row records, at the default page size (50).

### 9. No subscription, no batch get

The list stays "asked for when shown, nothing kept on the server" (`agents-session-list`'s goal). Brindle has no list that stays on screen: the palette lives seconds and lists again each time it opens. A subscription would need a server-side lifetime tied to a palette, a new core message, and its loss at a core restart, for rows that change while a palette is open. *Revisit* with a sessions sidebar or a pinned list. `_session/batch_get` serves pinned rows outside a page, which Brindle doesn't have.

### 10. The zone: Rewind and Fork on user messages

**Which entries** (pure, `src/agent/model/points.rs`, `message_actions(entry, conversation, agent, turn) -> MessageActions { rewind: bool, fork: bool }`):
- Rewind needs the entry's point to allow rewind, the agent to have declared `sessionRewind`, ACP v1, the agent ready, no turn running and an empty slot.
- Fork needs the point to allow fork, the conversation's `fork`, the agent ready and no turn running.
- When a turn runs the actions aren't drawn, rather than drawn disabled. A disabled action under every message for the length of a turn is noise.

**Drawn** in the user message's footer, as the reference's `MessageActions`. Each is a `Button` `ghost` `icon-xs` (the copy button's size, by the user's decision of 2026-12-14; the reference's is `icon-sm`) with a `Tooltip`:
- `undo-2`, tooltip "Rewind to here";
- `git-fork`, tooltip "Fork from here".

They are not keyboard stops: conversation lines and footers stay out of Tab (G9). The keyboard path is the palette actions below, which the user kept beside the buttons (question 1).

**Rewind confirmation.** Pressing Rewind opens an `AlertDialog`, with Cancel focused (the close confirmation's, `CloseTarget::Rewind { tab, zone, entry }`):
- title "Rewind the conversation?";
- body "AGENT forgets this message and everything after it. Files it changed aren't changed back.";
- action "Rewind".

Confirming sends `AGENT_REWIND`. A refusal shows on the window's notice line. On success the conversation shows the cut and the notice, and the input gets the text (decision 4).

**Fork** sends `AGENT_FORK` at once, since it changes nothing, then asks where to open (decision 5).

**Palette actions** (`src/actions.rs`, listed only in an agent zone, no default keys):
- `agent_rewind`, "Rewind Agent Conversation…": a Command palette of the zone's user messages that offer Rewind, newest first, each row the message's first line. Choosing one opens the confirmation.
- `agent_fork`, "Fork Agent Conversation…": a first row "Whole conversation" when the conversation has `fork`, then the user messages that offer Fork. Choosing one forks.
- Both are listed only while their action could run (`message_actions` for some entry, or `fork` for the whole).

**The dump** (`testing R2`):
- a user entry line gains ` point=rewind|fork|fork,rewind`;
- the zone's line gains ` rewinding` while one is out;
- the confirmation prints as `--- confirm rewind target=zone:ID entry=N`.

### 11. The palette with the index (`src/agent/conversations.rs`)

- **State words.** A row's detail reads `ago · STATE` after the time, as `open` does: `running`, `needs input`, `reviewing`, `failed`, nothing for idle or unknown. With both, `open` comes last. The time is `ago(prompted)`, else `ago(updated)`, since the agent orders by `prompted`. `latest_plan` (`-c`) takes the newest `prompted`, else `updated`. Cost and model aren't shown, so rows stay one quiet line. The dump has the state.
- **Archived conversations.** When the reply's `index` is set, the list's last row (after More…) is `Archived conversations…`. Choosing it lists again with `archived: true`: the palette's title becomes "Archived AGENT conversations in DIR", and Escape goes back to the active list. Its rows are the archived ones, with their own More….
- **Opening an archived conversation** sends `AGENT_ARCHIVE { archived: false }`, then opens it as any chosen conversation (`open_plan`), and the notice line says "Unarchived TITLE". A refused unarchive shows the reason and opens nothing. The captures (R4) split here: **Claude loads an archived conversation**, and **Codex refuses** with `-32603` ("Internal error") and its words in `data.details` ("session ID is archived. Run `codex unarchive ID` to unarchive it first."), not a specific code. Unarchiving first keeps one rule for both adapters, and Brindle can't tell Codex's refusal from another internal error by its code.
- **The row menu (G24, approved by the user 2026-12-13).** A right press on a row of the conversations palette, or shift-F10 on its highlighted row, opens a Context Menu for that row, as the terminal's and the tab strip's menus open (`Overlay::ContextMenu`):
  - on the active stage, `Rename…` and `Archive`;
  - on the archived stage, `Rename…` and `Unarchive`;
  - not on the `More…` and `Archived conversations…` rows, and not when the reply's `index` is unset (an agent without the index has no menu: archive and rename need it).
  - **`Rename…`** asks for the title in the "Rename conversation" prompt (`agents-clear-rename`), holding the row's title. `rename_target` sends it to the zone that shows the conversation, or as `AGENT_RENAME`. The palette then lists again, so the row shows its new title.
  - **`Archive`** archives the row at once (it is undone from the archived stage), the notice line says "Archived TITLE. It's under Archived conversations…", and the palette lists again without it. On a row marked `open` it is refused by `archive_plan`, sending nothing: the notice line says "close its zone first" (question 7).
  - **`Unarchive`** unarchives the row without opening it, the notice line says "Unarchived TITLE", and the archived stage lists again without it.
  - Escape closes the menu and leaves the palette as it was. An agent's refusal shows on the notice line, and the palette stays open.
  - There are **no** `Archive Agent Conversation…` or `Rename Agent Conversation…` palette actions (question 6).
- **The agent's words** (pure, `acp/reduce/failures.rs`'s `error_words(error) -> String`, *added for the captures*): a JSON-RPC error's `message`, then `: DETAILS` when `data.details` is a non-empty string, cleaned (`brindle_transcript::clean`) and bounded at `FIELD_LIMIT`. Codex's archived-load refusal then reads "Internal error: session ID is archived. Run `codex unarchive ID` to unarchive it first." rather than "Internal error". The four new requests and the continue refusal (`the agent couldn't continue the conversation: …`, which a row archived elsewhere since the palette listed reaches) use it.
- **The dump:** a row prints its state word as drawn. `--- palette conversations` gains `archived=yes` on the archived stage and `index=yes` when the reply said so. The row menu prints as any open menu (`--- menu items=Rename…|Archive highlighted=N`, `docs/reference/debug-hooks.md`), with `row=N` naming the row it belongs to.

### 12. `session/delete` is never sent

There is no Delete. The user decided "No deleting" for the list (`agents-session-list`, "The user's decisions"). With `sessionIndex` declared, Claude's delete removes the transcript for good, and Codex's deletes the thread, so archive is the only removal Brindle offers. A12 is no longer reachable for Claude, and was never reached.

### 13. Wire and state (`process R4`–`R6`, `R15`; `R1`–`R3`, `R12`)

Client protocol 4 and its transcript are unreleased (`v0.3.0` predates them; `brindle-transcript`'s crate doc says the `agents-*` changes amend them in place). This change amends them in place:

| Message or field | Number | Direction |
| --- | ---: | --- |
| `AGENT_REWIND { req, session, entry }` | 70 | client → core |
| `AGENT_FORK { req, session, entry? }` | 71 | client → core |
| `AGENT_ARCHIVE { req, session, conversation, archived }` | 72 | client → core |
| `AGENT_RENAME { req, session, conversation, title }` | 73 | client → core |
| `AGENT_FORKED { req, session, conversation: {id, cwd} }` | 48 | core → client |
| `AGENT_LIST.archived`, `AGENT_CONVERSATIONS.index`, `ListedConversation.{archived, state, prompted}` | — | optional, omitted when unset |
| `WELCOME.manage` | — | the core takes the four requests; set only on a connection that negotiated 4 |
| transcript: `Entry::User.point`, `Conversation.fork`, events `pointed`, `rewound` | — | omitted when unset; new kinds |

The numbers were checked against `main` at `95f078ad` (2026-12-13) and are unchanged: client 70–73 are inside the 70–76 block the designed changes claimed, which `AGENT_REPLY` 77 and `USAGE` 78 were numbered past, and core 48 is the number `USAGE_LEDGER` 49 was numbered past.

- *Chosen in implementation (task 1.2):* `RowState` travels in Brindle's own snake-case names (`running`, `idle`, `needs_input`, `reviewing`, `failed`), not AIR's; an unknown one never reaches the wire, since `list_row` leaves it out. `AGENT_ARCHIVE`'s `archived` is required, so an unarchive says `false`. The four requests' `policy::AgentRequest` entries landed with the codec, since the gate's match is exhaustive. Until task 4.1 added the handlers, the core left `manage` out and refused the four with "this terminal server doesn't manage conversations"; Brindle's connection drops an unasked `AGENT_FORKED`.
- **The four requests** join `policy::AgentRequest` for the by-name refusal below protocol 4. A client sends them, and offers the actions, only to a core that set `manage`, as `clear` does. So a Brindle meeting an older core build on a remote endpoint offers nothing that core would refuse.
- **A protocol 4 client of an older build** attached to the same session can't decode `pointed` or `rewound` (`Event::from_value` refuses an unknown kind). Its zone says it can no longer show the session until it is updated: the same accepted risk as `cleared` (`agents-clear-rename` decision 2).
- **Tests and fixtures:** each message, field and event gets a fixture written once (`remote-protocol`'s client fixtures; `transcript/tests/fixtures/v4/` `pointed.json`, `rewound.json`, `added-user-point.json`), a fuzz case, and codec or fold tests. Every existing fixture stays byte for byte, since each new field is omitted when unset.
- **Bounds** (`acp/limits.rs`): `cursor` at `FIELD_LIMIT`; `anchors` and `cursors` at most one entry per log entry plus 64, trimmed with the log; `Pointed` and `Rewound` within `MAX_EVENT`; a list's `MAX_CURSOR` at 16 KiB (decision 8).

**The ACP side** is read leniently:
- an unreadable `cursor_update` is ignored, never a failure of the session (`railway R5`), and a property test feeds it arbitrary JSON;
- an AIR record of another version is ignored;
- the agent's declaration missing reads as no index and no rewind.

**A core restart** restores the log with its points, and the anchors and cursors from the checkpoint.
- A rewind out at the restart is checkpointed as `Purpose::Rewind { entry }` without the client's request id, so the agent's late `rewound: true` still cuts the log. The cut must not be missed, or the zone would show turns the agent no longer has. The client's request fails with the connection's error, and the events reach the re-attached client.
- A fork, archive or rename out at a restart is not checkpointed, as a list isn't (`agents-session-list` flag 4). Its id is counted (`BeforeRequest`), and its late answer is a response to no request, ignored. A fork lost this way is a new conversation under Agent Conversations…; an archive or rename the agent did shows in the next list.

*Chosen in implementation (tasks 3.1–3.8), the reducer:*
- **Anchors** (decision 3). `reduce::Anchors { messages, cursors }` maps `messageId`s and placed cursor ids to entries; tool calls and compactions resolve from the log's own `call` and `compactionId`, so they aren't kept twice. "Identified" entries are tool calls, compactions and entries some `messageId` maps to. Placement runs on an update that carries an anchor when its cursor id isn't placed already; an unplaced id isn't remembered, so a later update of it that carries an anchor is tried again (an id that is never placed costs nothing to keep). Besides the per-map bound (one id per log entry plus 64, counted as the ids from the log's first kept entry to its next), both maps together hold at most `limits::ANCHORS_LIMIT` (1 MiB) of ids, each id's bytes plus `ANCHOR_OVERHEAD`: the per-entry bound alone would let ids of `MAX_CURSOR_ID` (64 KiB) pass what a checkpoint holds. `LARGEST_CHECKPOINT` counts twice that limit. A clear, a continue into another conversation and a rewind's cut forget the ids they drop; a rewind also forgets the cut tool calls and the chunk run.
- **Rewinding** (decision 4) is the awaited `Purpose::Rewind { req: Option<RequestId>, entry }` in `Rpc` (`rpc.rewinding()`), not a field of `Phase::Ready`, so the checkpoint keeps it as `[id, "rewind", entry]` and restores it with no client request. While it is out a prompt waits in the slot (`holds_prompts`), and `send_waiting` sends it after the answer; a resent held prompt waits the same way. An `AGENT_RETRY` meanwhile is refused as `ManageBusy`, as it is during a turn. Its answer marks the new `Moment::Rewound`. A refusal with no client to answer (a rewind restored after a core restart) is said in a warning notice. A rewind out whose answer is lost with the holder's tail is forgotten with the notice "the rewind's answer was lost while the terminal server restarted; the agent may have rewound the conversation". `-32602` reaches the reducer as the new `forms::Failure::InvalidParams` (v1's decoder reads the code), which removes the point and its cursor id.
- **Answers to the client** (decisions 4–7) are `Output::managed: Vec<Managed { req, result: Result<Settled, String> }>`, `Settled::{Done, Forked { id, cwd }}`. Closing the process (an exit, a fault, a restart) answers every rewind, fork, archive or rename out with its reason (`Rpc::forget_managed`). Until task 4.1 the core ignored the field and refused the four requests before stepping, so the four `Command` variants carried a `dead_code` expectation outside tests, which 4.1 removed.
- **Refusals' words**: "stop the agent's turn first" (a turn or a waiting prompt), "a rewind, clear or fork is under way", "the agent can't rewind conversations", "this message can't be rewound to", "the agent can't fork conversations", "this message can't be forked from", "the agent can't list archived conversations", "the agent can't archive conversations", "the agent can't rename its conversations", "close its zone first" (archiving the session's own conversation), "rename the session's own conversation in its zone", and "an earlier archive or rename of a conversation hasn't been answered yet" (one at a time). A held prompt refuses a rewind as `AlreadyQueued`; an empty title is `NoTitle`; an id past `MAX_LISTED_ID` is `TooLongToList`.
- **A fork** (decision 5) sends the conversation's own directory, refuses a turn before another manage request, and answers a fork whose id is empty, longer than `MAX_SESSION_ID` or holds a control character with "the agent's answer couldn't be read" (closing nothing). `session/close` goes only to an agent that offers `close`.
- **Archive and rename** (decisions 6, 7) are taken in `Ready` and `Choosing`. A rename's `-32600` with `data.reason` `archived` reads "an archived conversation can't be renamed"; any other error is `error_words`.
- **`error_words`** (decision 11, `reduce/failures.rs`) adds `: DETAILS` only for a non-empty string `data.details`, then cleans and cuts at `FIELD_LIMIT`; the continue refusal ("the agent couldn't continue the conversation: …") uses it.
- **The list** (decision 8): `Page.index` is the session's `air.index`; an index list always names its scope (`archived` or `unarchived`); a row's `prompted` is bounded as `updated` is.
- **The checkpoint** writes `air` (left out when none is declared), `forks` (left out when false) and `anchors: {messages, cursors}` as patches of ids to entries or `null`, as the outputs are (the base whole, a segment what changed). A restore refuses an id naming an entry the log doesn't hold, a cursor naming a non-user entry, either map past its bound or the byte limit, and a rewind naming no user entry.
- **The captures** replay through `reduce/manage_captures.rs` (test-only) in the capture's Windows directory: a `-load` capture as a fresh log's continue, the index captures as a choosing session, a later `session/new` as a clear, and each rewind or fork by the user entry whose point holds its cursor. A request Brindle refuses before sending (a rewind mid-turn, a cursor no entry holds) is skipped with its answer. The pre-AIR snapshot test ignores `Conversation.fork`, which its snapshots predate.

*Chosen in implementation (tasks 4.1–4.4), the core's shell and the real-role tests:*
- **"The asking client's connection."** The core notes `(req, connection)` in the agent's memory-only `Agent::asked` before it steps one of the four (the step may answer at once), forgets the note when the step refuses, and sends each `Output::managed` answer to the noted connection alone, after the step's events, so a rewind's `OK` follows its cut. An answer with no note (its connection gone, or after a core restart, where a restored rewind has no request) is logged and dropped. Connection tokens are never reused, so a note can't reach a later connection.
- **The answers' words** are the reducer's, prefixed `session ID: ` as every other agent command's refusal is (`managed_answer`).
- **`WELCOME.manage`** is `policy::offers_manage(protocol)`, protocol 4 only, as `clear`.
- **The fake agent** gained no step: the AIR `initialize` answer, message ids and cursors are `respond`s and `send`s of whole lines, and the four requests and the index list are methods an `expect` names, answered with the captured shapes. The parser test `steps_play_an_agent_that_manages_its_conversations` holds them, and the tests' script helpers are `support::fake_agent::{declaring, MANAGES, MANAGES_AIR, said_as, cursor_after}`.
- **The real-role tests** (`remote-agent/tests/agents/session_management.rs`) also cover an agent without AIR or fork refused by name, a rename to blank words, a whole fork, a fork's error with `data.details`, and the second rewind refused while one is out; the prompt held during a rewind is shown by the slot (`waiting`) until the answer, since the agent reads its stdin in order either way.

*Chosen in implementation (tasks 5.1–5.3), Brindle's models:*
- **`message_actions`** (`src/agent/model/points.rs`) takes the entry, the conversation, `AgentNow { ready, manages }` and `TurnNow { running, waiting, managing }`. Besides decision 10's conditions, both actions need the core's `manage` (decision 13: nothing is offered that the core would refuse) and no rewind or clear sent from the zone under way (`managing`), which the core would refuse as "a rewind, clear or fork is under way". The whole fork (`whole_fork`) needs the same but a point. A palette row's label is the message's first non-blank line, else its attachments counted ("2 attachments"), else "Empty message".
- **The rewind's request** is `Sent::Rewind { entry, text }` in the zone's ledger, which keeps the text because the cut comes before the `OK`: the `OK` returns `Replied::SetDraft(text)` only while the input (`ChatModel::typed`'s text) is empty, and a refusal, or one that couldn't go, `Replied::RewindRefused("the conversation wasn't rewound: …")` for the notice line; one held while the session starts is dropped, nothing cut. `rewinding()` is that request waiting, the dump's ` rewinding`. The fork's request and `AGENT_FORKED` are task 6.2's and 6.3's (`fork_refused` holds its words). `ChatModel::set_manages` takes `WELCOME.manage`, which the client's connection reads from task 6.2 on.
- **The dump**: ` point=…` follows ` attachments=N` on a user entry's line, and ` rewinding` follows `continue=` on the `--- agent` line.
- **The row menu** (G24): `ConversationsModel::row_menu(ix)` gives `RowMenu { row, listed, items }`, each `RowItem { action, refused }`. On a row marked "open" Archive is drawn disabled with "close its zone first" as its description (the orchestrating brief's reading of question 7), and `archive_plan` refuses it too, so a row that opens in a zone while the menu shows still sends nothing. Rename… stays enabled there and goes through the zone (`rename_target`). The notices are `archived_notice` and `unarchived_notice`.
- **The archived stage** is `Scope::Archived` beside `Stage`: `Pick::Archived` from the active list's last row (after More…) and Escape's `Back::Relist` both empty the list and show it listing, so the shell only asks for the new scope's first page; a row there confirms as `Pick::Unarchive`. Its empty text is "no archived conversation in DIR". `Page.index` is set from `AGENT_CONVERSATIONS.index` by task 6.4, with the archived list's request, so until then the palette shows neither the archived row nor a menu.

*Chosen in implementation (tasks 6.1–6.4), Brindle's shell and UI:*
- **G24 in `brindle-ui`** is `Command::set_item_menus(true)`: an enabled item's right press (highlighting it), shift-F10 (`ListItemMenu`, bound in `UiCommand`) on the highlighted item, and assistive technology's ShowContextMenu emit `CommandEvent::ItemMenu { item, via }`, `via` the press or the item's last painted bounds (`ItemMenuVia::at`: the press's position, else the bounds' bottom-left). The owner opens its `ContextMenu` there; Command draws no menu itself. The gallery's inline Command takes item menus, with a check of shift-F10 and Escape.
- **The row menu shows in the window's one context menu while the palette overlay stays open** (its `RowMenu` kept on `ConversationsPalette`), rather than as `Overlay::ContextMenu`, which would close the palette under it: Escape closes the menu alone, focus going back to the palette's filter, as decision 11 asks. A choice reaches `context_menu_selected`, which asks the palette first.
- **Rename…'s prompt** replaces the palette for its time (`PaletteKind::RenameConversation` holds the palette's state), and the palette comes back when it closes, submitted or not; a blank title sends nothing. A row a zone shows is renamed through that zone's `Agent::rename` (its `/rename` route), the palette listing again at once; a listed one goes as `AGENT_RENAME` and lists again on the `OK`.
- **The footer's actions** are `ButtonSize::IconXs` ghost buttons with tooltips, after the existing copy button and the same size (the user's decision, 2026-12-14, in place of the reference's icon-sm; listed in `ui/README.md`'s constraints). Since the footer's height follows them, `Agent` splices a user message's last part again when its actions come, go or change (`actions_key` gates the check, `actions_shown` finds them), so the list measures it anew.
- **`manage` reaches the model** after each drained chunk of events (`follow_manages`, from the link's `offers_manage`), and before a press acts.
- **The palettes' titles** are "Rewind the conversation to…", "Fork the conversation from…" and, for a fork's question, "Open the fork in…" (`PaletteRole::AgentPoints` for all three). The fork's question takes the zone's profile (the config's of that name, as the conversations palette does) and host, and the cwd `AGENT_FORKED` names; Escape there says "The fork wasn't opened. It's under Agent Conversations…" on the notice line.
- **The rewind confirmation's AGENT** is the zone's agent label (`ChatModel::agent_label`), the name its messages show.
- **`Agent::list_scoped(cursor, archived, purpose)`** lists either scope; `Agent::list` is its active-scope form. More… on the archived stage lists the archived scope's next page.

*Chosen in implementation (tasks 6.5–7.3), the e2e cases and the docs:*
- **The debug hooks already press the secondary button** (`--right-click`, `Run::right_click_element`), so `agent-conversations-archive-rename` opens the row menu both ways, shift-F10 first and `--right-click @palette-row:0` second; no hook was added.
- **A fork's zone loads the fork** (`session/load`, its replay shown), as any new zone continuing a listed conversation does, so the cases' second agent run expects `session/load`, and so does the archived row the `-r` chooser opens.
- **The archive and archived cases run on a `-r` launch's chooser**, one agent process, and list in the suite's own directory, which a launch with no `-d` lists in and the palette filters the rows by.
- **Task 7.3's note** went into `agents-acp-v2`'s proposal (its item 7, "The follow-ups' v2 halves"), since that change has no design yet. `openspec validate agents-acp-v2 --strict` fails as on main, for its missing deltas (a proposal-only change), with nothing new from the note.

**A Brindle crash** re-attaches and gets the points and the cut in the page. A fork question that was open is lost, and the fork is under Agent Conversations….

**An upgrade** moves the log and the checkpoint as today. An unreleased checkpoint format has no older reader to keep (the user's rule for unshipped formats).

### 14. ACP v2 (`agents-acp-v2`)

- Both adapters serve rewind on ACP v1 only. On v2 the agent has no `_session/rewind` and no `sessionRewind`, so `message_actions` offers no Rewind there.
- v2 announces cursors to every client, and its `session/fork` takes a `cursorId`. `agents-acp-v2`'s decoder hands v2's `cursor_update` to the same `place` and `Request::Fork`.
- The session index is served on v2 too, through the same `_meta`. `acp/air.rs` names no version, so v2's module calls the same readers.

Nothing here waits for v2. That change's design should say so when it is written (task 7.3).

### 15. Tests (`testing R1`–`R13`)

- **Unit:**
  - `place` over each anchor type and position, the live `after` case, the end cursor with no user entry after it, a compaction anchor, unidentified entries between, a cursor between identified entries, an unknown id;
  - uses replaced, cleared and kept;
  - `rewind_answer` and each refusal's words;
  - `error_words` with and without `data.details`;
  - the agent's declaration (absent, other version, malformed);
  - `list_row`, with and without `state`;
  - the reducer's rewind, fork, archive and rename steps and every refusal;
  - `Rewound`'s fold, page and replay;
  - the client's `message_actions`, `rename_target`, `archive_plan`, the rows' detail, the row menu's items per stage, `latest_plan` with `prompted`, and the restored draft.
- **Captures:** the reducer replays every capture of the requests below; each list capture through `list_row`.
- **Protocol:** fixtures and fuzzing as in decision 13.
- **Real roles** (`remote-agent/tests/agents.rs`, the fake ACP agent scripting `cursor_update`, `_session/rewind` and its refusals, `session/fork`, `_session/archive`, `_session/unarchive`, `_session/rename` and the index's `session/list`):
  - a rewind cuts and is answered;
  - a refused rewind cuts nothing;
  - a core SIGKILLed with a rewind out cuts on the late answer;
  - a fork's `session/close` and `AGENT_FORKED`;
  - archive and rename through a chooser;
  - an archived list.
- **Entity and Workspace (GPUI test windows):** the message actions shown and hidden; the confirmation; the restored draft; the fork question; the palette's archived stage; the row menu by shift-F10 on each stage, its rename, archive and unarchive, and the refused archive of an `open` row.
- **E2E** (`tests/e2e/cases/agent_air_sessions.rs`, `needs_fake_agent()`): `agent-rewind`, `agent-rewind-refused`, `agent-fork-message`, `agent-fork-whole`, `agent-conversations-archived`, `agent-conversations-archive-rename` (the row menu by `--key shift-f10` and a `--click` with the secondary button where the debug hooks have one).
- **Manual** (`docs/manual-checks/README.md`): pointer presses on the message actions and their tooltips, and a right press on a palette row; a real Claude and Codex rewind (Codex's `backgroundWork` with a background terminal by its shell's yield time, not `Start-Process`), fork and archive.

## Design system

Reference URLs are at the pinned commit (`ui/README.md`, "Reference"); "follows" means no difference.

| Part | Follows | Difference | Kind |
| --- | --- | --- | --- |
| Rewind and Fork under a user message | Message's actions (https://ui.shadcn.com/docs/ai-elements/radix/message, `MessageActions`/`MessageAction`), as `brindle-ui`'s `Message` footer: `Button variant=ghost size=icon-sm` (https://ui.shadcn.com/docs/components/radix/button) with a `Tooltip` (https://ui.shadcn.com/docs/components/radix/tooltip); lucide `undo-2`, `git-fork` | not keyboard stops; `icon-xs`, the copy button's size | follows; constraints approved (G9: conversation lines stay out of Tab; the palette actions are the keyboard path; `icon-xs` by the user's decision, 2026-12-14) |
| Rewind confirmation | Alert Dialog (https://ui.shadcn.com/docs/components/radix/alert-dialog), the close confirmation's | title, body and action text only | follows |
| The rewind notice | the conversation's notice entry, as today | — | follows (unchanged part) |
| A refusal | the window's notice line, as other refusals | — | follows (unchanged part) |
| Where a fork opens | the conversations palette's open-in question (Split Right, Split Down, New Tab), a Command (https://ui.shadcn.com/docs/components/radix/command) | — | follows (unchanged part) |
| Rewind and Fork palettes | Command, in a dialog, as the other palettes; one item per message, its first line | — | follows |
| A row's state word | `CommandItem`'s detail text, as `ago · open` today | one more word after ` · ` | follows (unchanged part) |
| `Archived conversations…` and the archived stage | a Command item, as `More…`; the stage a re-listed Command with its own title | — | follows |
| Rename prompt | the existing "Rename conversation" prompt (`agents-clear-rename`) | — | follows (unchanged part) |
| **Per-row actions in the conversations palette** (Rename…, Archive on a row) | none: shadcn's Command items have one action, and the reference shows no menu on a Command item | a Context Menu (https://ui.shadcn.com/docs/components/radix/context-menu) on a row, opened by a right press or shift-F10, with Rename… and Archive (Unarchive on the archived stage) | **gap G24, approved by the user 2026-12-13**; built (task 6.1), listed in `ui/README.md`'s approved gaps (task 7.2) |

No Brindle addition beyond G24. `undo-2` and `git-fork` are lucide icons, added to `brindle-ui`'s icon set if missing.

## Capture requests

Real agents can't be run here. These go to the brindle-windows session, which runs them with `scripts/capture-air.py` (new scenarios, task 0.2) in throwaway directories. Each log goes to `remote-agent/tests/fixtures/acp/<agent>-<version>-air-<name>.log`.

Every run uses this change's declaration: AIR capabilities plus `sessionIndex` and `sessionRewind`, and `session.cursors: {}`. Scrub as the existing logs are:
- the user's name in paths is `user`;
- emails are `user@example.com`;
- Claude's "Remote Control connected" links are `session_REDACTED`;
- conversations in a list that the capture didn't make are `redacted-N` entries of the same shape and times;
- costs are kept.

No subagent runs a real agent. claude-agent-acp ≥ 0.117 and codex-acp ≥ 2.13 unless noted.

1. **R1 `cursors`** (both adapters; tasks 2.2, 3.1). `initialize` (record the whole answer: `_meta.jetbrains.air.capabilities`, `sessionCapabilities`), `session/new`, three short prompts ("Say one", "Say two", "Say three").
   - Record every `cursor_update` (id, anchor, capabilities, `_meta`) and every chunk's `messageId`.
   - Then end the agent, start another, and `session/load` the conversation, recording the replayed `user_message_chunk`s' `messageId`s and the cursors.
   - Repeat once without `session.cursors` (`-nocursors`), to see whether Claude needs it.
   - Needed: anchor forms live and replayed, whether user messages carry ids, which cursors carry `rewind`, and the end cursor.
2. **R2 `rewind`** (both; tasks 3.2, 3.3). After R1's three prompts:
   - `_session/rewind` at the cursor before prompt 3 while idle; record the answer, every update after it, then one more prompt and its cursors, then `session/list`;
   - in a new conversation, send a prompt that runs about 30 seconds ("Run `ping -n 30 127.0.0.1`") and rewind mid-turn (`busy`);
   - start a background command (Claude: ask it to run `ping -n 60 127.0.0.1` in the background; Codex: a background terminal) and rewind (`backgroundWork`);
   - Claude only: `/compact` after two prompts, then a third, then rewind before prompt 1's successor (`beforeCompaction`);
   - rewind with a made-up cursor id (`-32602`).
3. **R3 `fork`** (both, and Copilot and Antigravity for the whole fork if they advertise `sessionCapabilities.fork`; tasks 3.5, 4.4).
   - `session/fork` without a cursor, then with the cursor before prompt 2;
   - record each answer, any updates for the new session, then `session/close` of the new session and its answer;
   - then `session/load` of each fork in a new agent process (the replay and its cursors), then `session/list`.
4. **R4 `index`** (both; tasks 2.3, 3.6, 3.7).
   - `session/list` with `_meta.jetbrains.air.list {limit: 2}` and follow `nextCursor` to the end;
   - with `{limit: 100, archived: "archived"}`;
   - `_session/rename` of a conversation not loaded on this connection; `_session/archive` of it; the archived list; `_session/rename` of the archived one (Codex refuses); `session/load` of it in a new process (Codex refuses); `_session/unarchive`;
   - `_session/archive` of an unknown id (`-32002`);
   - record each `session/list` row's `_meta` whole, and the `state` of a row while another process runs it.
5. **R5 `delete-not-sent`** (Claude, a check only): confirm from the log of R1–R4 that no `session/delete` went out. Nothing to record otherwise.
6. **R6 `others`** (Copilot ≥ 1.0.124, Antigravity ≥ 1.5.27; task 3.8). `initialize` with this declaration, one prompt, `session/list`. Needed: that both still start, answer and list, and send no `cursor_update`.

Tasks 2.2, 2.3, 3.1–3.8 and 4.4 consume these captures. Until a capture exists, each task builds from the docs' shapes, with hand-written fixtures marked `handwritten-*`, and is not checked off until its capture replays.

### Capture results (2026-12-11)

Captured by `scripts/capture-air.py --declare session` against claude-agent-acp 0.117.1, codex-acp 2.14.0, Copilot 1.0.124 and Antigravity 1.5.27. The logs are `remote-agent/tests/fixtures/acp/<agent>-<version>-air-<scenario>[-<step>].log`; a step is a later process of the same scenario (`-load`, `-load-N`, `-setup`, `-load-archived`, `-running`). The findings that differ from the design, or that it left open:

- **R1 live cursors.** Both adapters anchor every live cursor `after` the last agent message, and no live prompt is echoed as a `user_message_chunk`. Each prompt's `before:` cursor (fork, rewind) and the previous turn's `after:` end cursor (fork only) share that anchor; decision 3's `after` rule places them. The end cursor comes first.
- **R1 replay.** Both replay each user message with a `messageId`, and anchor each `before:` cursor `before` it. The end cursor is anchored `after` the last agent message. The first prompt has no cursor in either form. Claude's cursor id is `before:` + the user message's `messageId`; Codex's ids differ from the message ids.
- **R1 without `session.cursors`.** Claude sends no `cursor_update`, live or replayed (`-cursors-nocursors`). Codex wasn't run without it.
- **R2 rewind.**
  - Idle, both answer `{"rewound": true}`. Claude then sends `config_option_update`, its "Remote Control connected" chunk and `available_commands_update`; Codex sends `session_info_update`. Neither sends a `cursor_update` or a replay.
  - Busy, both answer `{"rewound": false, "reason": "busy"}`.
  - Background work: both answer `{"rewound": false, "reason": "backgroundWork"}`. Asked plainly for "a background terminal", Codex starts a detached process (`Start-Process`), which isn't background work it tracks, and that rewind goes through. The capture asks it by its shell's yield time instead.
  - Before a compaction, Claude answers `{"rewound": false, "reason": "beforeCompaction"}`.
  - A made-up cursor and the cursor just rewound to are both `-32602`, with `data.cursorId`.
  - The next prompt after a rewind gets a fresh `before:` cursor, and the list shows the cut conversation as usual.
- **R3 fork.**
  - Claude sends the new session `available_commands_update`, `session_info_update` and its "Remote Control connected" chunk before the answer. Codex sends it nothing.
  - Both answer `session/close` of the fork with `{}`.
  - A fork at the cursor before prompt 2 replays prompt 1 and an end cursor only.
  - Claude lists forks as `TITLE (fork)` with `_meta…forkedFrom`.
  - Copilot advertises no `fork`. Antigravity advertises it and forks the whole conversation; it sends no cursors, so `cursorId` was sent as `null`.
- **R4 index.**
  - Both page with `limit: 2` and an opaque `nextCursor`; Codex's starts `air-list:`. Both cursors carry the directory path in base64, scrubbed and re-encoded in the logs.
  - An empty archived list is `{"sessions": []}` from Claude and adds `"nextCursor": null` from Codex.
  - Rows: Claude's `_meta.jetbrains.air` has `archived`, `lastPromptAt`, `model`, `state` (`running` while another process runs the conversation, else `idle`), `lastTurnEndedAt`, and `cost` only for a conversation this connection ran. Codex's has `archived`, `lastPromptAt` and `model`, and **no `state`**, even while another process runs it.
  - Renaming an archived conversation: Codex refuses as decision 7 says (`-32600`, `data.reason: "archived"`), but **Claude renames it**.
  - Loading an archived conversation: Codex refuses with **`-32603`** and `data.details` ("is archived. Run `codex unarchive …`"), not a specific code. **Claude loads it.**
  - An unknown id is `-32002` from both.
- **R5.** No `session/delete` went out in any log.
- **R6.** Copilot and Antigravity start, answer, list and send no `cursor_update` with this declaration. Antigravity's list ignores `cwd`; its other conversations are `redacted-N` rows.

**Folded into the design (2026-12-13):**
- Decision 1: both adapters need `session.cursors`; R6 confirmed.
- Decision 2: where the agent's declaration sits, and what each captured agent declares.
- Decision 3: what the captures send live, replayed, after a compaction and after a rewind; the end cursor ignored because nothing follows its anchor yet; unidentified entries not counted as between; a muted replay's cursors counted and not applied (was: placed).
- Decision 4: Claude keeps offering Rewind before a compaction and refuses it; `-32602`'s `data.cursorId`.
- Decision 5: a whole fork leaves `cursorId` out; the fork's own updates dropped by the session filter; what a fork replays.
- Decisions 6 and 7: `-32002`'s words; Claude renames an archived conversation, Codex refuses.
- Decision 8: paging, `nextCursor: null`, `MAX_CURSOR` raised to 16 KiB, Codex's rows without `state`, `lastPromptAt`'s form.
- Decision 11: Codex's `-32603` with `data.details` for an archived load, and `error_words` to show it.

## Risks / Trade-offs

- [The AIR docs and the cursors RFD are experimental and unstable] → every record is versioned and read leniently, cursors are read by hand and ignored when unreadable, and the captures pin named adapter versions. A changed shape is a reviewable decoder change.
- [Claude's list now pages at 50 where it came whole] → Brindle asks for 100, and "More…" pages, as it does for other agents.
- [Live v1 cursors are anchored to "the last entity the client holds", which may not be what Brindle holds (a relayed text, a notice) or may sit after a dropped entry] → `place` places only what it can prove, and ignores the rest, so a message may lack Rewind but never gets the wrong cursor. In R1 and R2 every prompt but the first got its point.
- [Claude keeps `rewind` on cursors before a compaction] → the message offers Rewind and the agent refuses with `beforeCompaction`, said in plain words; nothing is cut.
- [Codex refuses a load of an archived thread with a generic `-32603`] → Brindle unarchives before opening, and `error_words` shows Codex's `data.details` when a row archived elsewhere is opened anyway.
- [A rewind answer lost at a core restart would leave the log uncut] → the rewind is checkpointed (decision 13).
- [Rewind doesn't revert files] → the confirmation and the notice say so; both adapters' rule.
- [A fork costs a second agent start] → one process per session. The fork's history is copied by the agent, not replayed through Brindle.
- [An older build's client attached to a session with points can't read `pointed`] → the accepted risk of `cleared`; protocol 4 is unreleased.
- [Declaring `sessionRewind` and `cursors` changes the traffic of every Claude and Codex session] → R1 and R6 capture it, and every capture replays through the reducer with no fault.
- [Archived conversations are one row away, and opening one unarchives it] → the user chose this (question 5); the row menu's Unarchive unarchives without opening.

## Migration Plan

1. Capture requests R1–R6 were made on 2026-12-11 and merged with this change; task groups 1 and 2 build on them.
2. Task groups 1 to 7 build in order. `agents-air-codex` and this change both edit the AIR constant, and whichever lands second rebases.
3. Nothing persisted outside the unreleased protocol and checkpoint, so a rollback is a revert. A conversation rewound, forked or archived stays so in the agent's own store, as it would after the same action in AIR.

## Open questions for the user

Each was decided as recommended while the user was away; the user answered them on 2026-12-13 (`decisions.md`). **UX** marks a user-facing call.

1. **UX: Where Rewind and Fork are offered** (decision 10). *Recommended:* icon buttons in every rewindable user message's footer, always shown as the reference's MessageActions are, plus the two palette actions. *Alternatives:* palette actions only; or the buttons only on the last few user messages. **Answered: as recommended.**
2. **UX: Rewind confirmation** (decision 10). *Recommended:* always confirm (AlertDialog, Cancel focused). *Alternative:* no confirmation, and Undo on the notice line. The agent can't undo a rewind, so an Undo button couldn't keep its promise. **Answered: as recommended.**
3. **UX: The rewound message back in the input** (decision 4). *Recommended:* yes, its text when the input is empty (AIR's "edit a message"); attachments aren't restored. *Alternative:* the input left alone. **Answered: as recommended.**
4. **UX: Where a fork opens** (decision 5). *Recommended:* the open-in question (Split Right, Split Down, New Tab), as a chosen conversation. *Alternative:* always Split Right. **Answered: as recommended.**
5. **UX: Archived conversations** (decision 11). *Recommended:* hidden, under a last row `Archived conversations…`; opening one unarchives it. *Alternatives:* archived rows shown inline and marked `archived`; opening without unarchiving (Codex then refuses to load). **Answered: as recommended.**
6. **UX: Archive and rename actions** (decision 11). *Recommended:* separate palette actions `Archive Agent Conversation…` and `Rename Agent Conversation…`, and no Unarchive action (opening unarchives). *Alternative:* gap G24's context menu on rows, which needs the user's approval before it is built (design R3). **Answered: the alternative.** A row menu (a right press or shift-F10 on a conversations-palette row) with `Rename…` and `Archive` (`Unarchive` on the archived stage), and no separate palette actions. Decision 11, the design-system table, the specs and tasks 5.3, 6.1, 6.4, 6.5 and 7.2 follow it.
7. **UX: A conversation open in a zone** (decision 7). *Recommended:* it can't be archived from the palette ("close its zone first"), and renaming it goes through the zone. *Alternative:* archiving closes the zone's session and leaves the zone stopped. **Answered: as recommended.**
8. **UX: Row details** (decision 11). *Recommended:* the state word after the time (`running`, `needs input`, `reviewing`, `failed`); no cost or model. *Alternative:* the cost too, for Claude conversations this connection ran. **Answered: as recommended**, the state word only when the agent reports one (Codex reports none, R4).
9. **Gap G24 (design R3):** per-row actions in the conversations palette as a Context Menu on a Command item. Not built until approved. **Answered: approved** (with question 6).
10. **Subscription** (decision 9). *Recommended:* none until Brindle has a list that stays on screen. *Alternative:* subscribe while the palette is open. **Answered: as recommended.**

One reading the answers left to the design: the user's words for the archived stage's menu ("Rename… and Archive (Unarchive on the archived stage)") replace Archive with Unarchive and keep Rename…, so the archived stage offers Rename… too, and Codex's refusal of it is said in words (decision 7).
