# Design

## Context

See `proposal.md` for why. Today (research of the feedback batch, `research-usage.md` §0–§1, at `0fb8590e`; captures at f0ec50ed and 79e6c920 on `capture/feedback-batch-20261217`, cited and not copied):

- **What the agents send.** claude-agent-acp 0.118.1 and codex-acp 2.16.1 both put `quota: {}` in `initialize`'s `agentCapabilities`. They speak ACP's "Quotas and limits" RFD (https://agentclientprotocol.com/rfds/quotas-and-limits.md), unstable behind the schema crate's `unstable_quota` feature: the request `quota/status` (no params, no session needed) answers a snapshot; the notification `quota/status_update` carries a whole snapshot that replaces the last, never replayed, connection-scoped (not a `session/update`). A snapshot is `{pools: [{poolId, label?, description?, url?, state?: available|exhausted|unavailable, meters: [{meterId, label?, usedPercent?, used?, limit?, remaining?, unit?, window? (ISO 8601 duration), resetsAt? (RFC 3339), status?: ok|warning|exceeded}]}]}`; a prompt refused at a limit is error `-32003` with `data {poolId?, meterId?, resetsAt?}`.
- **Captured (JOB C, Windows, ACP v1).** `quota/status` answers with params `{}`, `{sessionId}` or none, before any `session/new` (Codex), with no turn and no tokens, in about 2 s. Claude's pools: `plan` (`five_hour` `PT5H`, `seven_day` `P7D`, `usedPercent` with one decimal), `seven_day_fable` ("Fable weekly"), `extra_usage` (unavailable, no meters). Codex's: `codex` (`primary`, "30d limit", `P30D`, whole percents), `credits` (exhausted, no meters). Claude pushes `quota/status_update` after every `quota/status` and as usage changes during a prompt (10.6 → 10.7 → 10.9); **Codex pushed none**, though its share went 16 → 17 over the prompt.
- **Probed live (the brindle-windows session, 2026-12-19, claude-agent-acp 0.118.1 and codex-acp 2.16.1; reported by that session, not observed here).** Both advertise `"quota": {}`. Claude answers `quota/status` before any session with `{"pools": []}`, and pushes `quota/status_update` during a turn; its second push added `seven_day_fable` with a share in decimals while the model was `haiku`. Codex answers with `codex` (`primary`, "30d limit", `P30D`, no `status`) and `credits` (`exhausted`, `meters: []`) while the plan is at 17% and turns succeed, so an exhausted pool without meters is no limit reached.
- **What Brindle does with it.** Nothing: `acp/v1/decode.rs`'s `notification_kind` maps every method but `session/update` and `$/cancel_request` to `NotificationKind::Other`, and `acp/share.rs` routes `Other` to `RouteKey::Nobody`. The schema crate is pinned `=1.22.0` with default features off; 1.23.0 and later have `unstable_quota` (the local index cache lists 1.23.0 to 1.25.0).
- **Limits today.** Claude's `usage_update._meta["_claude/rateLimit"]` is kept in `SessionDetails.usage` (`agents-session-info`); Codex's rollout `rate_limits` in `SessionDetails.files["codex"]` (`agents-usage-codex`). The client reads both in `src/agent/model/limits.rs` (`claude_limits`, `codex_limits`, `conversation_limits` → `Limits { windows: Vec<LimitWindow>, … }`), and the Context card draws a section per window (`ContextValues::limits`, G10). The ledger keeps the last raw value per `(profile, agent)` as `LimitsReport { source: LimitSource::{Claude, Codex}, value, reported_at }`, and the Usage section parses it with the same functions.
- **The shared process.** One agent process may serve several sessions (`agents-shared-process`); `acp/share.rs`'s pure `Connection` owns slot 0's request ids (the greeting's) and routes each line by a `RouteKey`.
- **Message numbers.** `agents-git-status` claims client 79 and core 50; 81 and 51 are free (80 was claimed by a change since dropped and is free too) (checked 2026-12-18 in `remote-protocol/src/client.rs` and the open changes, and again on 2026-12-19 at 45328157 before implementation: the highest client message is `USAGE` (78), the highest core message `USAGE_LEDGER` (49)).

## Goals / Non-Goals

**Goals:**

- Every window an agent states over ACP, with its used share, reset and status, in the zone and Settings › Usage, as fresh as the agent makes it, at no turn's cost.
- One closed model that every source of limits maps onto, so the zone and the section read each source the same way.
- Every outcome a value: a snapshot, an unreadable one, no answer, an agent without quota.

**Non-Goals:**

- Antigravity: its own change (`agents-usage-antigravity`). Gemini CLI is out of scope (replaced by Antigravity), and Copilot's quota waits for Copilot to adopt ACP's quota channel, with no Brindle-side reader (both the user's decisions of 2026-12-18); Copilot keeps showing its AI credits as today.
- Hidden `/usage` or `/status` turns (D9.2): they write sessions to the agent's history and answer in prose.
- Starting an agent process to read its limits (D9.3).
- Budgets or alerts of Brindle's own (D10.5).
- Removing the `_claude/rateLimit` and rollout readers: they stay for adapters older than `quota` (Open Questions).

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `QuotaSnapshot`, `QuotaPool`, `QuotaMeter`, `WindowLength`, `PoolState`, `MeterStatus`, `QuotaSource`, `Amounts`; `SessionDetails.quota` | shared types (`types R1`) | `brindle-transcript`, `transcript/src/quota.rs` (new), `event.rs` |
| `QUOTA_READ`, `QUOTA`, `WELCOME.quota` | codec (`process R6`) | `brindle-remote-protocol`, `remote-protocol/src/client.rs` |
| Reading `quota/status_update`, `quota/status`'s answer and `-32003`; writing `quota/status`; the `quota` capability | pure, ACP v1 only (`ports R14`) | `remote-agent/src/acp/v1/{decode,encode}.rs` |
| `NotificationKind::Quota`, `Initialized.quota`, `Failure::QuotaExceeded`, the dialect items | forms and seam (`ports R14`) | `acp/forms.rs`, `acp/dialect.rs` |
| `QuotaWatch`: when to ask, what is in flight, what is due | pure (`fcis R1`, `R2`) | `acp/quota.rs` (new, `PURE_MODULES`) |
| Routing a connection-wide line; the process's snapshot; slot 0's `quota/status` | pure | `acp/share.rs` (`Connection`, `RouteKey::Connection`) |
| A session's conversation taking a snapshot (`Input::Quota`), the ledger report | pure (the reducer) | `acp/reduce/` (`info.rs`, `usage.rs`) |
| `LimitSource::Quota`, the fallback rule | pure | `remote-agent/src/usage/mod.rs`, `usage/fold.rs` |
| Waking at `QuotaWatch::due`, writing the request, `QUOTA_READ` and its wait | server role (loop) | `remote-agent/src/server/core/agents.rs`, `core/usage.rs` |
| Sending `QUOTA_READ`, routing `QUOTA` | client (`types R9`) | `brindle`, `src/server/client` |
| `Limits` from any source, pool scopes, window names, staleness, the quota-exceeded words | GPUI-free model (`fcis R1`) | `src/agent/model/limits.rs`, `src/agent/model/quota.rs` (new) |
| The Context card's sections | shell (entity), composes only (`design R5`) | `src/agent/view.rs` (unchanged drawing, new values) |
| The Usage section's limits and its fresh read | model and shell | `src/settings_dialog/usage_model.rs`, `usage.rs` |
| The dump's limit lines | GPUI-free model | `src/agent/model/dump.rs` |

No crate gains a dependency (`ports R3`), and no module crosses its band (`ports R15`): `brindle-transcript` holds the types both binaries read; `acp/quota.rs` is Band 2 beside the reducer; the client's model is Band 4, which the settings dialog (Band 3) already names.

## Decisions

### 1. ACP quota first, the old readers as fallbacks (D9.1)

For a conversation, the zone's limits come from the first of: the agent's quota snapshot (`details.quota`), Claude's `_claude/rateLimit` (`details.usage`), Codex's rollout `rate_limits` (`details.files["codex"]`). The first present source is used whole; windows are never merged across sources, since two sources' windows can disagree by a turn and have different names. Claude's and Codex's readers keep running and their values stay in the conversation (the user's rule: keep every field the agent sends), so an adapter older than `quota`, or one whose `quota/status` fails before any snapshot, shows what it shows today. The ledger takes a fallback report only from an agent process that doesn't offer `quota` (decision 6), so a process that offers it never flips Settings › Usage between sources; a later process that doesn't offer it (an older adapter, or one that dropped the unstable capability) replaces the snapshot with its fallback, the latest report standing (the user's decision of 2026-12-19, against a ledger rule that kept a snapshot over every later fallback: a stuck snapshot is harder to notice than a change of source).

Alternative: keep extending `_claude/rateLimit` (adding `usageScopes`) and the rollout reader. Rejected: `usageScopes.others` names a model's window only by an opaque id (`264d05e766ec`), Claude's extra-usage pool isn't there, and the rollout is as fresh as the last turn and only readable on the agent's host.

### 2. Hand-decoded in the v1 module; the schema crate stays at `=1.22.0` (`ports R1`–`R3`, `R14`)

The quota messages are read and written by hand from the raw JSON inside `acp/v1/`, as `cursor_update`, `prompt_suggestions_update`, a chunk's `messageId` and `sessionCapabilities.fork` already are, because the crate's types for them are behind features Brindle keeps off. Reasons, against `cargo update -p agent-client-protocol-schema` to 1.23 or later with `unstable_quota`:

- **Tolerance.** The RFD is unstable and every field but the ids is optional; the crate's serde types fail the whole snapshot on one odd field, where a hand decoder drops one meter and keeps the rest (`railway R5`, spec "An unreadable quota changes nothing else"), and keeps unknown keys (the user's rule for what agents send), which typed structs drop.
- **One move at a time.** A bump moves every v1 type the decoder leans on (`agents-sessions` decision 5's leniency spike was per version), and the pin moves with the v2 work anyway (`agents-acp-v2`). Mixing it into this change would make a quota change a schema migration.
- **Size.** `decode.rs` already avoids the crate's large enums for the helper's size (its module doc, check 2); a new feature adds types the helper doesn't need.

The pin moves when the RFD stabilises (no feature needed) or when `agents-acp-v2` moves it; then the hand decoder may give way to the crate's types if they read as tolerantly. `Cargo.lock` is untouched.

The forms are version-free: `NotificationKind::Quota`, `Initialized.quota: bool` (anything but an object reads as not offered), `Failure::QuotaExceeded { pool: Option<String>, meter: Option<String>, resets_at: Option<String> }`, and the snapshot itself as `brindle_transcript::QuotaSnapshot`. `Dialect` gains `quota_status_request(&self) -> Value` and `quota_snapshot(&self, params: &Value) -> QuotaRead`, matched once each in `acp/dialect.rs`. `agents-acp-v2`, still open, must add the same items for v2 (the RFD is one for both versions); until it lands there is no `Dialect::V2` to match (Open Questions).

### 3. The model (`types R1`, `R5`, `R7`)

```rust
// brindle-transcript, transcript/src/quota.rs
pub struct QuotaSnapshot {
    pub source: QuotaSource,
    pub observed_at: u64,              // epoch seconds, the server's wall clock when received or read
    pub pools: Vec<QuotaPool>,
    pub extra: Map<String, Value>,     // the snapshot's other keys, `_meta` included, as sent
    pub omitted: u32,                  // pools, meters or keys left out past a bound or unreadable
}
pub enum QuotaSource { Acp, AgyCli, Other(String) } // every reader's value declared here; a later one decodes as Other
pub struct QuotaPool { pub id: String, pub label: Option<String>, pub description: Option<String>,
                       pub url: Option<String>, pub state: PoolState, pub meters: Vec<QuotaMeter>,
                       pub extra: Map<String, Value> }
pub enum PoolState { Available, Exhausted, Unavailable, Unstated, Other(String) }
pub struct QuotaMeter { pub id: String, pub label: Option<String>, pub window: WindowLength,
                        pub used: Option<Share>, pub amounts: Option<Amounts>,
                        pub resets_at: Option<u64>, pub status: MeterStatus,
                        pub extra: Map<String, Value> }
pub enum WindowLength { Minutes(u64), Months(u32), Unstated, Other(String) }
pub struct Share(u32);                 // tenths of a percent used, may pass 1000 (usage over the limit)
pub struct Amounts { pub used: Option<Nano>, pub limit: Option<Nano>, pub remaining: Option<Nano>, pub unit: Unit }
pub enum Unit { Currency(String), Requests, Other(String) }
pub enum MeterStatus { Ok, Warning, Exceeded, Unstated, Other(String) }
```

- **Used, not remaining** (D9.5): `usedPercent` is kept as `Share` (tenths, so Claude's 10.6 survives); a source that states what's left (Antigravity) converts once in its own decoder. A meter with only `used` and `limit` gets its share from them, one named conversion (`Share::of_amounts`).
- **Windows** parse the ISO 8601 durations ACP uses: `PTnH`, `PTnM`, `PnD`, `PnW` to minutes; `PnM` and `PnY` to months; anything else is `Other(text)`, named as sent (spec "A limit window is named by its length").
- **Times** parse RFC 3339 to epoch seconds at the boundary; an unreadable `resetsAt` is `None` (the window is then not shown in the zone, the existing rule "Which window is nearest its limit").
- **Text and unknown values** keep their words: `PoolState::Other` and `MeterStatus::Other` read as `Unstated` for warnings but print as sent; an unknown key goes to `extra`.
- **Ids** (`poolId`, `meterId`) are cleaned (`clean`, control characters replaced) in a snapshot as in a `-32003`'s data, so a refusal names the pool and meter the snapshot holds, and no raw agent text reaches the zone where an id stands in for a missing label.
- **Every source declared here.** `QuotaSource` names `AgyCli`, the value `agents-usage-antigravity` sets, from the start, and reads any other text as `Other(text)`. `details.quota` rides in every `Conversation` event, and a client of this change that met an unknown value of a closed enum would refuse the event and break the session; so that reader adds no value, and any later reader's value reads as `Other` on a client that predates it (spec `agent-sessions` "Transcript event forms are fixed for each protocol version": the field and its values are first released together, here).
- Ruled out: a share without its meter, a remaining share stored as used, an amount without its unit, a snapshot without its time or source.

`SessionDetails` gains `quota: Option<QuotaSnapshot>`, typed, omitted when `None` (so every encoding without it is unchanged, `process R5`). It is filled only by the server: never from a `session_info_update` key.

### 4. Per agent process: routing and the watch (`fcis R1`, `R2`; `process R3`)

`quota/status_update` names no session, so `share.rs`'s `line_key` routes `NotificationKind::Quota` to a new `RouteKey::Connection`, and an answer to a slot-0 id other than the greeting's to the same place. The connection decodes it through its dialect (`Dialect::quota_snapshot`), keeps the process's last snapshot (`Connection.quota`), and hands it to each member's reducer as `Input::Quota(snapshot)`, which sets the conversation's `details.quota` and sends the conversation (spec "The server keeps the agent's quota"). A member joining a process with a snapshot gets it with its `Joined` (spec "A second session joins"). A snapshot replaces the last one whole, a pool it no longer names going with it: the RFD defines each update as the full state, not a partial one, so the user's rule that a partial update never clears a kept field (`session_info_update`, `usage_update`) doesn't apply; what does apply is that nothing the agent sent is dropped (unknown keys kept in `extra`) and that an unreadable or failed read clears nothing. Routing stays under the process's `catch_unwind` unit (`process R3`).

- **No pools is "nothing yet".** Claude answers the greeting's `quota/status` with `{"pools": []}` before its first session (the probe of 2026-12-19). A snapshot with no pools is neither handed to the members nor kept, nor counted as received (so a turn that began before it still asks): it can't clear a snapshot a push gave, whichever arrives first. An agent whose account really has no pools shows none either way.
- **An unchanged read refreshes its time.** A read whose pools and meters say what the members hold (`same_quota`, the read time aside) goes to them only once their copy is `QUOTA_REFRESH` (30 minutes) old (`share::passes_on`); the connection's kept snapshot is the one the members hold, so its time is the time they were given. Codex's `P30D` share is in whole percents and can sit at one value for hours of turns: without this, the conversation and the ledger would keep the first read's time and show `· read 6h ago` and the `old` mark although the core read it a minute ago. 30 minutes is well under the 6-hour stale mark (decision 9), and bounds what an unchanged read costs (a conversation sent, a checkpoint saved, a ledger report) to twice an hour per process.
- **Before the conversation opens.** The core writes the greeting's `quota/status` right after the first member's `session/new`, and Codex answers it in about 2 s, before `session/new` may be answered; a member joining a process that holds a snapshot gets it before its own conversation opens. The reducer keeps such a snapshot for the conversation that opens (`opening_quota`) and reports it to the ledger then, once per change, since opening the conversation reports nothing. A member still waiting for its process (`Phase::Spawning`) isn't greeted and has no agent name, so it ignores a snapshot until `Joined`: the core hands it the process's snapshot right after, and that is the one reported, under the agent's name.

When to ask is a pure model held by the connection:

```rust
pub enum Ask { Greeted, TurnEnded, ClientAsked }
pub struct QuotaWatch { offered: bool, in_flight: Option<(RequestId, u64)>, last_asked: Option<u64>,
                        last_received: Option<u64>, due: Option<u64> }
impl QuotaWatch {
    pub fn on(&mut self, ask: Ask, turn_began: Option<u64>, now: u64) -> Option<SendQuota>;
    pub fn received(&mut self, now: u64);           // a push or an answer
    pub fn answered(&mut self, id: RequestId, now: u64) -> Option<SendQuota>; // a due ask goes now
    pub fn due(&self) -> Option<u64>;               // the loop wakes then
    pub fn tick(&mut self, now: u64) -> Option<SendQuota>;
}
```

- **Greeted:** ask once `initialize` is answered with `quota` offered. Claude may answer from nothing before its first session ("before the first session, there is no query to read through", `quota-status.ts`); its later pushes fill it.
- **TurnEnded:** when any member's turn ends, ask only if nothing was received since that turn began (`turn_began`; so Claude, which pushes, is never asked after a turn) and the last turn-end ask was at least `TURN_FLOOR` (60 s) ago; inside the floor, set `due` to the floor's end, so the last turn of a burst is always caught.
- **ClientAsked:** ask unless something was received or asked in the last 60 s (`CLIENT_FLOOR`).
- At most one request in flight; a trigger while one is in flight is folded into it. An answer that is an error, unreadable or missing after `QUOTA_TIMEOUT` (10 s) clears the in-flight slot and keeps the snapshot (spec "An unreadable quota changes nothing else").
- An agent that doesn't offer `quota` is never asked (`offered: false`).

The core's loop writes the request line the watch returns to the process (slot 0's next id) and wakes at `due`, as it already wakes for the ledger's `SAVE_EVERY`. The reducer reports each turn's start and end time through the shell's clock (`fcis R2`).

### 5. A refused turn (`railway R6`)

`-32003` on a `session/prompt` answer maps, in `acp/v1/` only (`ports R14`), to `Failure::QuotaExceeded`, which the turn shows as the failed turn's text. In the transcript it is protocol 4's existing `TurnState::Failed { message }` (`"turn": "failed"`) gaining one optional field, `limit: Option<LimitHit>`, with `LimitHit { pool: Option<String>, meter: Option<String>, resets_at: Option<u64> }` (`brindle-transcript`, `event.rs`), omitted when `None` so every other failed turn encodes as before; `message` is the agent's error message, so a client that ignores `limit` shows the refusal as today's failed turn (spec `agent-sessions` "Transcript event forms are fixed for each protocol version": an optional field, no new kind or value). The bound is `acp/limits.rs`'s field limit on each text. The client words it from the conversation's snapshot: the named meter's window name (`5h`) when the snapshot has the pool and meter, and the time to `resetsAt` (spec "A turn refused at a limit says so"). The time to the reset needs a clock: the view passes the `now` it reads once per refresh for the limit sections into `prompt_state`, and the held prompt's row (`ChatModel::queue_at(now)`) and the dump's `limit-failure=` read at it; the model's kept row and the notification, which absorb words without a clock, leave the reset out. The session takes the next prompt; nothing is retried.

### 6. The ledger (`agent-usage-ledger`)

`LimitSource` gains `Quota`: the value is the `QuotaSnapshot`'s JSON, at most 16 KiB (`MAX_QUOTA`), the previous one kept past it. The reducer reports it on every snapshot its connection passes on (a change, or the same values once `QUOTA_REFRESH` old, decision 4), whether or not the member's conversation has opened, once per process per profile (the connection's members may name different profiles; each distinct one gets the report). For an agent process whose `initialize` offered `quota`, the reducer stops reporting `_claude/rateLimit` and Codex's `rate_limits` to the ledger (they stay in the conversation), so that process's fallback never replaces its snapshot in the ledger (spec "Another report doesn't replace the quota"). This per-process gate is the only one: the ledger keeps the latest report per `(profile, agent)` whatever its source, so a later process that doesn't offer quota replaces the snapshot with its fallback (spec "A later process without quota"; the user's decision of 2026-12-19, decision 1). The ledger keeps one entry per `(profile, agent)` as now. On the wire `source` is the string `quota`; an older client reads it as a source it doesn't know (the section already shows those as unread).

The ledger file format 1 is amended in place (the user's rule for unshipped formats, `agents-usage-ledger` decision 11): a `limits` entry may have `source: "quota"`; an older build reads it as unknown and keeps it.

### 7. The wire (`process R4`–`R6`)

- `QUOTA_READ` (client → core, **81**): `{req}`. Sessionless, like `USAGE`.
- `QUOTA` (core → client, **51**): `{req, limits: [UsageLimits]}`, the same entries `USAGE_LEDGER.limits` carries, within its 256 KiB budget.
- `WELCOME.quota?`, set on a connection that negotiated 4 by a core that takes `QUOTA_READ`.
- **`SessionDetails.quota`** rides in every `Conversation` the core sends (the transcript events, `MSG_TRANSCRIPT`); its bound joins `acp/limits.rs`'s table and `CONVERSATION_EVENT`'s budget (16 pools × 16 meters, 256-byte texts, 16 KiB encoded).

The core handles `QUOTA_READ` by stepping `ClientAsked` on every live connection that offers quota, then answering when each asked one has answered or after `QUOTA_WAIT` (4 s), with the ledger's limits then; one `QUOTA_READ` in flight per client, a second joining the first.

These amend client protocol 4 in place (the user's standing rule; as `USAGE` and `agents-git-status`'s `GIT_STATUS` do). Protocol 4, the agent checkpoint and the ledger's format 1 have all been released; amending them in place, with no compatibility reader, is the user's decision of 2026-12-16, reaffirmed on 2026-12-18: the user is their only consumer. Versions meeting: a new client and an older core: no `quota` in `WELCOME`, so no `QUOTA_READ`; the older core's conversations have no `details.quota` and the zone uses the fallbacks. An old client and a new core: it never sends `QUOTA_READ`; it ignores `details.quota` (serde's default; checked by a transcript test) and reads `source: "quota"` limits as unknown.

Transcripts (`remote-protocol/tests/transcripts.rs`): `client-quota-read`, `client-quota` (a Claude and a Codex entry), `client-welcome-quota`; existing `WELCOME` and `USAGE_LEDGER` transcripts unchanged byte for byte. In `brindle-transcript`: a conversation with `details.quota` (every field, and one with `extra` and `omitted`), and an old conversation decoding with `quota: None`. Decoders of `QUOTA_READ`, `QUOTA` and `QuotaSnapshot` join `fuzz.rs`. ACP fixtures (`remote-agent/tests/fixtures/acp/`): minimal `quota/status_update` and `quota/status` answers derived from the JOB C logs (Claude's three pools, Codex's two, ids and values kept, nothing else of the logs; the raw logs stay on the capture branch, D8.3).

### 8. Restarts, crashes and upgrades (`process R1`–`R3`, `R12`)

- **Core restart:** each session's conversation, `details.quota` included, is in its checkpoint, so it survives (spec "Core killed after a snapshot"). The connection's `QuotaWatch` and `Connection.quota` are memory only: an adopted connection starts with an empty watch and asks at the next turn end (and takes the agent's next push); its first snapshot replaces what the members held. The checkpoint format of the agent session is amended in place (an optional field).
- **Brindle crash or client exit:** nothing changes; the core keeps reading.
- **Upgrade:** as a core restart; the new core reads the old checkpoint (no `quota` field is `None`).
- **The agent's exit and a new process for the conversation:** the conversation keeps its last snapshot, shown with its age (decision 9), until the new process's first snapshot replaces it (spec "A conversation keeps the agent's quota"). ACP says a new connection starts with none; Brindle keeps the account's last known state, marked by its time, rather than show nothing.
- **The holder:** untouched (`process R1`).

### 9. What the client shows (D9.5; `fcis R1`)

`src/agent/model/quota.rs` (pure):

```rust
pub enum PoolScope { Plan, Model(String), Extra, Other } // the readers' changes add theirs (`types R12`)
pub fn scope_of(agent_name: &str, source: QuotaSource, pool: &QuotaPool) -> PoolScope;
pub fn limits_of(details: &SessionDetails) -> Option<LimitsFrom>; // decision 1's order
pub enum LimitsFrom { Quota(QuotaSnapshot), Claude(Limits), Codex(Limits) }
pub fn zone_windows(from: &LimitsFrom, model: Option<&str>, now: EpochSeconds) -> Vec<ShownLimit>;
pub fn section_windows(from: &LimitsFrom, now: EpochSeconds) -> Vec<ShownPool>;
```

- **Scope** is the agent's naming, one table per agent, keyed by its `initialize` name as `agent_files::Source` is: Claude's `plan` is `Plan`, `extra_usage` `Extra`, `seven_day_<m>` `Model(m)`; Codex's `codex` `Plan`, `credits` `Extra`; any other pool `Other` (shown like `Plan`). A new agent's pools show in full until named.
- **The zone** (spec "Which of the agent's quota windows show"): `Plan` and `Other` windows; a `Model(m)` pool's windows only while the conversation's current model option value contains `m` (case-insensitive) or one of them is marked; an `Extra` meter with amounts as `Extra $12.40 / $50.00` while its pool is `Available`; nothing for a pool without meters. Names from the window length (`5h`, `Week`, `30d`, `Month`), a `Model` pool's windows prefixed by its label (`Fable weekly`). Warning and reached follow the existing rules with the quota's statuses (specs "A limit near its end is marked", "A reached limit says so").
- **A pool's state is the agent's words.** `exhausted`, `unavailable` and any other state mark nothing by themselves: only a meter's status or share marks or reaches a window. Codex's `credits` is `exhausted` with no meters while the plan is at 17% and turns succeed (the probe of 2026-12-19), so it shows nothing in the zone, and in the section reads `Credits · exhausted` as a plain item, with no `limit reached`.
- **A model's pool the conversation isn't on** (Claude's `seven_day_fable` under `haiku`) is kept and shown in the section as sent, its share rounded down as every share is; in the zone it follows the rule above.
- **Borrowed, not copied.** `LimitsFrom::Quota` borrows the conversation's snapshot: the zone reads it on every render and every 1 s reset tick (`process R14`).
- **Staleness** (spec "A limit read long ago is marked"): a snapshot whose `observed_at` is more than `STALE_AFTER` (6 h) before `now` adds `· read Nh ago`. The zone's existing 1 s reset tick recomputes it; nothing new is timed.
- **The Usage section** shows every pool and meter per `(host, profile, agent)`, with pool state for pools without meters (`Extra usage · unavailable`, "Disabled by your organization" from `description`), `url` as plain text (no link: the section has no link component in reach), the report time in UTC as today and marked old past 6 h.
- `conversation_limits` becomes `limits_of`; `claude_limits` and `codex_limits` stay, producing `Limits` for their fallback.
- The dump: `--- limits zone=ID source=quota|claude|codex observed=… windows=[…]` (existing line gains `source` and `observed`), and a `pools=` list with each pool's id, state and meter count.

### 10. The Usage section's fresh read

On show, beside each host's `USAGE` (unchanged), the section sends `QUOTA_READ` to a host whose `WELCOME` has `quota` (`client::existing` for remotes, never connecting, as `USAGE`), on the background executor (`process R13`); `UsageModel::quota_answer(asked, host, limits)` replaces that host's limits, ignoring an answer for an earlier ask (spec "Leaving before the answer"). `USAGE_WAIT` (5 s) bounds it too. A host without `quota` shows its `USAGE_LEDGER` limits only.

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| A quota window in the Context card (name, share, reset, `read Nh ago`, bar) | AI Elements Context, https://ai-sdk.dev/elements/components/context, through `ContextUsage`'s limit sections | approved gap G10 (`ContextValues::limits`), unchanged: new values only |
| Extra usage in the Context card (`Extra $12.40 / $50.00`, bar) | the same limit section | approved gap G10; the text is the owner's |
| The turn's quota-exceeded failure | the failed turn's existing error row (AI Elements Message, https://ai-sdk.dev/elements/components/message, as drawn today) | none: new text |
| The Usage section's pools per profile | Item, https://ui.shadcn.com/docs/components/item, grouped with ItemGroup per profile, each window an Item holding Progress, https://ui.shadcn.com/docs/components/progress (as the section's limit items today) | none |
| A pool without windows (`Extra usage · unavailable`) | Item with its description (Item's `ItemDescription`) | none |
| "old" mark on a report | Badge (`outline`), https://ui.shadcn.com/docs/components/badge (as "no current profile") | none |

No new gap; G36 is not used.

## Risks / Trade-offs

- [The RFD is unstable and may rename fields] → per-field tolerant decoding, unknown keys kept, the fallbacks untouched; a rename shows as a meter left out (counted in `omitted`, in the dump) rather than a broken session.
- [Claude's `quota/status` spins a fresh usage read on each call, through a live session's query] → Claude is never asked after a turn (it pushes); the client's ask is floored at 60 s per process.
- [Codex's after-turn read is a network fetch per turn] → once a minute at most per process, the last turn of a burst caught by `due`.
- [A model's pool matched by name] → the zone shows a model's window only on a match or a warning; a wrong match shows one more window, never hides a warning; Settings › Usage shows all.
- [A shared process serving profiles with different names] → the ledger report goes to each profile; the section shows the same account twice, which is what it is.
- [Old snapshots after an agent's exit] → shown with their age; a reset passed hides the window (existing rule).

## Migration Plan

Nothing migrates. Older cores keep working with the fallbacks; older clients ignore the new field and source. Rollback drops the field and messages; the ledger's `quota` entries read as unknown in older builds and are kept.

## Open Questions

- When to drop the `_claude/rateLimit` and rollout readers: recommended after two releases of both adapters with `quota`, in a change of its own.
- Asking again after a meter's `resetsAt` passes (the research's suggestion) while the process is live: left out; the zone already hides a passed window, and the next turn or push refreshes it.
- `agents-acp-v2` must implement `quota_status_request` and `quota_snapshot` for v2 when it lands; recorded here because that change is open and this one can't edit it.
