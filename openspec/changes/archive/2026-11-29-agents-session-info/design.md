# Design

## Context

See proposal.md for why. The code this design rests on, at `main` ecd51ab9 (after the agent review's changes 1–7):

- **`usage_update` today.** `acp/v1/decode.rs`'s `session_update` dispatches on `sessionUpdate` by hand; `usage_update` falls to `Update::Ignored { kind }`, which the reducer (`acp/reduce/mod.rs`, `Step::update`) drops.
- **The captures** (`remote-agent/tests/fixtures/acp/*.log`): every `usage_update` has integer `used` and `size`.
  - Codex 2.12 sends one per model call, `size` 258400.
  - Copilot 1.0.115 one per turn, `size` 922000.
  - Antigravity 1.5.16 two per turn, the first `used: 0`, `size` 1048576.
  - Claude 0.112 sends several per turn with `_meta` (`_claude/model`, `_claude/rateLimit`), and one at the turn's end with `cost: {amount, currency: "USD"}`. With Opus (`claude-agent-acp-0.112.0-reject.log`) the mid-turn updates say `size` 400000 and the turn's last says 1000000. In `claude-agent-acp-0.112.0-list.log` the first turn ends at `0.0052265` and the second at `0.00275095`, which read as per-turn costs; the later captures (`origin/capture/session-info`, decision 15) show Claude 0.113's cost cumulative over three turns.
  - No other agent sends `cost`.
- **The later captures** (cherry-picked from `origin/capture/session-info`): `claude-agent-acp-0.113.0-{set-title,usage-cost}.log`, `codex-acp-2.12.1-{set-title,usage-cost}.log`, `copilot-1.0.117-usage-cost.log` and `agy-1.5.17-usage-cost.log`, made on Windows with `scripts/capture-session-info.py`. Decision 14 has the inventory of every key they and the earlier captures send.
- **The conversation.** `brindle_transcript::Conversation { id, cwd, continuation, title? }` travels as `Event::Conversation`, replaced whole. `Step::ready` builds it on every start and keeps the title when the ACP session id is the same; `Step::retitle` re-emits it when a `session_info_update` changes the title, for the log's own session only, applied and not counted during a muted load. Brindle's fold marks it `turn_or_agent`, and the absorb copies it under the lock with the turn and the agent's state (`agents-absorb-cost`).
- **The session list.** `SessionInfo.agent` is `AgentInfo { activity, name? }` (`remote-protocol/src/client.rs`), built by the core's `Agent::info` (`server/core/agents.rs`). `brindle-remote list` (`server/cli.rs`'s `list_line`) puts `agent: <activity>` in the title column. The sessions palette (`src/picker/sessions.rs`'s `session_row`) labels an agent row `agent · <status>`, with its command, directory and age as the detail.
- **`session/set_title`.** The pinned schema crate (1.22.0) defines it behind `unstable_session_set_title`, a feature Brindle doesn't enable. The request is `{ sessionId, title }` (a required, non-null string). The answer is `{ title }`, the title the agent stored (it may normalise it), which clients should show. After a successful answer the agent should not replace the title with one it makes up. The capability is `agentCapabilities.sessionCapabilities.title: {}`. The Claude 0.112 and Codex 2.12 captures advertise it; Copilot, Antigravity and claude-code-acp 0.16 don't. No capture shows the method taken.
- **The footer under the prompt input** (`agents-commands`): `PromptInput::set_footer(Vec<FooterItem { key, label }>)`, small ghost buttons separated by `·`, each press asking the owner, none a stop. `AgentView` fills it from `ChatModel::option_items()`.
- **Renaming a tab.** The rename prompt's submit calls `Tab::set_manual_title`; a manual title wins over every zone's automatic title.
- **Versions.** Client protocol 4 and checkpoint format 2 are unreleased. The last release, v0.3.0 (2026-11-04), predates both, and no release followed it (`git tag`, `CHANGELOG.md`). The agent series amends both in place.

## Goals / Non-Goals

**Goals:**
- An agent zone shows how full the context window is, and warns when it is nearly full.
- Usage is the session's state on the server, so every client, restart and upgrade sees the same.
- A detached agent session's title shows in `brindle-remote list` and the sessions palette.
- Renaming an agent's tab names its conversation in the agent too, when the agent can store a title.
- No new transcript event kind, and every existing fixture passes unchanged.

**Goals, added on 2026-11-29** (decision 14): every key an agent sends in `session_info_update` and `usage_update` is kept, `_meta` included, whether ACP defines it or not; the session's cost shows beside the usage (decision 15), and when the conversation last changed in the sessions palette (decision 16).

**Non-Goals:** showing Claude's `_meta` model and rate limits, or Codex's thread status, anywhere but the dump (decision 17); a notification or notice near the limit; the profile's name in the sessions palette row; ACP v2 (`agents-acp-v2`, which maps the same forms); renaming a conversation that isn't the renamed tab's active zone, or one whose agent isn't running; any config key.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `ContextUsage { used, size }`; `Conversation.usage` and `Conversation.retitle` | pure, shared contract | `brindle-transcript`, `transcript/src/event.rs` (and `fuzz.rs`) |
| `Conversation.details: Box<SessionDetails { updated_at?, cost?, info, usage, omitted }>`, `Cost { amount, currency }` (decision 14) | pure, shared contract | `brindle-transcript`, `transcript/src/event.rs` (and `fuzz.rs`) |
| `AgentInfo.title`, `AgentInfo.updated_at`; `MSG_AGENT_SET_TITLE` (30), `ToCore::AgentSetTitle(AgentSetTitle)` | wire | `brindle-remote-protocol`, `remote-protocol/src/client.rs` (and `fuzz.rs`) |
| `Update::SessionInfo(InfoUpdate)`, `Update::Usage(UsageUpdate)`, `CostForm`, `Initialized::retitle`, `Request::SetTitle`; the dialect's `set_title_result` | pure, plain data | `brindle-remote-agent`, `acp/forms.rs`, `acp/dialect.rs` |
| Applying a session or usage update, the merge and its bounds (decision 14) | pure | `acp/reduce/info.rs`, `acp/limits.rs` (`DETAILS_LIMIT`, `MAX_UPDATED_AT`, `MAX_CURRENCY`, `CONVERSATION_EVENT`) |
| `cost_label`, `session_note`, the dump's `--- session-info` line; `session_row`'s update time | GPUI-free model, pure | `src/agent/model/{usage, dump}.rs`, `src/picker/sessions.rs` |
| v1: `usage_update`, `sessionCapabilities.title`, `session/set_title` and its answer | pure | `acp/v1/{decode, encode}.rs` |
| Applying usage; carrying it and `retitle` in `ready`; `Command::SetTitle`, its checks, `Purpose::SetTitle` and the answer | pure | `acp/reduce/{mod, lifecycle, text}.rs`, `acp/rpc.rs` |
| The greeting's `retitle` in the checkpoint's phase | pure | `acp/checkpoint/state.rs` |
| `AGENT_SET_TITLE`'s handling and refusal by name below 4; `info()`'s title | shell (loop handler) | `server/core/{clients, agents, policy}.rs` |
| `list_line`'s title | pure | `server/cli.rs` |
| The client's request (`Requests::set_title`, `AgentLink::set_title`, `Session::set_title`) | shell | `src/agent/mod.rs`, `src/remote/`, `src/remote/local/{session, connection, endpoint_env}.rs` |
| `usage_note`, `ChatModel::usage_note`, `ChatModel::retitle`, the dump's `--- usage` line | GPUI-free model | `brindle`, `src/agent/model/usage.rs`, `model/dump.rs` |
| The footer note; a rename passed to the active agent zone | shell (entity) | `src/agent/view.rs`, `src/agent/mod.rs`, `src/zone_view.rs`, `src/workspace.rs` |
| `session_row`'s title | pure | `src/picker/sessions.rs` |
| `PromptInput::set_footer_note`, `FooterNote`, `FooterTone` | component | `brindle-ui`, `ui/src/components/prompt_input.rs`, shown in `ui/examples/gallery.rs` |

No crate reference and no closed dependency list changes (`ports R1`, `R3`). ACP is still decoded only in `acp/`, v1's names only in `acp/v1/` (`ports R3`, `R14`). No schema crate feature is enabled: the capability and the answer are read by hand, as the unstable `models` list is.

## Decisions

### 1. Usage is a field of the conversation (`types R1`, `R10`; `process R4`, `R5`)

```rust
pub struct Conversation {
    pub id: String,
    pub cwd: String,
    pub continuation: Continuation,
    pub title: Option<String>,                 // skip_serializing_if none, as now
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<ContextUsage>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub retitle: bool,                         // decision 8
}

/// How full the conversation's context window is, in tokens, as the agent last said.
pub struct ContextUsage { pub used: u64, pub size: u64 }
```

- **Why here.** The context window belongs to the agent's ACP session, as the title does. `Conversation` is already replaced whole, replayed, paged and checkpointed with the log. So, as for the title, a new ACP session can't inherit the last one's usage, and the fold, replay, page and checkpoint need nothing new. "Not said yet" is `None`, never zeros.
- **The cost of the choice.** Every usage change re-sends the conversation: its id, directory and title, a few hundred bytes. Codex sends about four usage updates a turn, so a turn adds about a kilobyte to the log's events. The client's fold marks it `turn_or_agent` and copies the turn, the agent's state and the conversation under the lock, which is small (`agents-absorb-cost` decision 2).
- **Encoding.** `"usage": {"used": N, "size": N}` and `"retitle": true` inside `conversation`, each left out when unset, so every `conversation-*.json` fixture encodes byte for byte. `conversation-usage.json` and `conversation-retitle.json` are added. `Event::from_value` ignores unknown fields, so a protocol 4 client from before this change reads the conversation as before.
- *Rejected:* a new `Event::Usage` kind with its own fold state, replay position and page rule, and a rule tying it to the conversation's id anyway; and a field of `AgentState::Ready`, which would lose the usage when the agent stops and say nothing on a reattach to a stopped zone.

### 2. Reading `usage_update` (`acp/v1/decode.rs`; `railway R5`)

- `session_update` decodes `"sessionUpdate": "usage_update"` by hand into `Update::Usage(ContextUsage { used, size })`. `used` and `size` must be JSON integers that fit a `u64`. A missing, negative, fractional or non-number one is `BadParams`, which skips that one update as any malformed update is (logged, never an error to the session).
- ~~`cost` and `_meta` aren't read (decision 4).~~ Superseded by decision 14: `cost` is read, and every other key is kept as sent.
- The capture tests decode every captured `usage_update` into `Update::Usage`, each agent's first one asserted exactly.

### 3. The reducer (`acp/reduce/`; `fcis R1`–`R3`)

- **Applying it** (`Step::usage`, beside `retitle`). It applies only when the update names the log's conversation's session, and only when the usage differs from the conversation's. Then it emits `Event::Conversation { conversation: Conversation { usage: Some(usage), ..current } }`; otherwise nothing. Before the log has the session's conversation (an update ahead of `session/new`'s answer) it does nothing, as a title does. Claude's repeats (the same `used` with other `_meta`) send nothing.
- **During a load's replay** it is state, not log: applied, muted or shown, and not counted among the muted updates, as titles, commands and options are.
- **Across restarts** `ready` keeps the usage, like the title, when the start's ACP session is the log's conversation's (a login's restart, a continue by resume or load). A new `session/new` starts with none. A stopped agent's conversation keeps its last usage, so a stopped zone still shows how full it was.
- **No bound is needed:** the event is under 6 KiB even with a 4 KiB directory and a 256-character title, far inside `MAX_EVENT` (`agents-event-bounds`); the fuzzed reducer's I1 check covers it.

### 4. Cost is neither kept nor shown (decided by the implementer, flagged; superseded by decision 15)

*Superseded on 2026-11-29:* capture request 2 answered it. Claude 0.113's cost is cumulative (decision 15), so the cost is kept and shown. The original reasoning follows.

The unit itself is clear: only Claude sends `cost`, always `"USD"`, an ISO 4217 code. What the amount measures is not. ACP defines it as the session's cumulative cost, but Claude's falls from one turn to the next (`0.0052265`, then `0.00275095`), so it is at best the last turn's cost, and the captures can't say which. A figure labelled as the session's cost would mislead, and a figure with no stated scope is no use. So `cost` isn't decoded. A follow-up can show it once an adapter's cost is cumulative, which a capture of two turns with any agent that sends it would settle.

### 5. The zone shows usage at the end of the footer row (`src/agent/model/usage.rs`; `fcis R1`, `R5`; decided by the implementer, flagged)

```rust
pub struct UsageNote { pub label: String, pub level: UsageLevel, pub percent: Option<u64> }
pub enum UsageLevel { Normal, High }
pub const HIGH_USAGE_PERCENT: u64 = 80;
pub fn usage_note(usage: ContextUsage) -> UsageNote
```

- **What it reads.** `Context 7% · 29.8k/400k`: the share used, then the tokens used and the window's size. The share alone would hide the agent's own swings in `size` (Claude's 400k and 1M within one turn), and the numbers alone are slow to read. The share is rounded down, so 99.6% reads `99%`, never a full window that isn't. Over the size it reads as said (`103%`). A `size` of 0 gives `Context 29.8k` with no share, normal.
- **Token counts:** under 1,000 as written (`950`); under 100,000 in thousands with one decimal, a trailing `.0` dropped (`9.4k`, `29.8k`, `14k`); under a million in whole thousands (`258k`, `922k`); then in millions with one decimal, `.0` dropped (`1M`, `1.5M`). The thresholds use integers only.
- **The warning:** `UsageLevel::High` from 80% (`used × 100 ≥ size × 80`, in `u128`), drawn in the warning colour. Agents compact at about 90–95%, so 80% leaves a few turns to act. Below 80%, and with no size, it is `Normal`, drawn muted like the options.
- **Where.** It sits at the end of the row under the prompt input, after the options, so the controls on the left stay where they were. It isn't pressable and isn't a stop. With no usage there is no note, and with no options and no usage no footer row, as now. `ChatModel::usage_note()` reads the conversation the zone last saw, so a reattach, a respawn and a stopped agent follow the conversation (decision 3).
- *Rejected:* a header element (the header holds the title and the split buttons, and has no room at narrow widths); a bar (a new component, for the same information); a notice in the conversation near the limit, which would add to the log for something the agent itself acts on.

### 6. `brindle-ui`'s footer note (`ports R2`)

`PromptInput::set_footer_note(Option<FooterNote>)` with `FooterNote { label: SharedString, tone: FooterTone }` and `FooterTone::{Muted, Warning}`. It is plain text at the row's right end (`ml_auto` in the wrapping row), muted or in `warning`. It isn't pressable and isn't a stop, and setting the same note again draws nothing. The footer row shows when it has items or a note. The gallery shows a row with three items and a note, and one with a warning note alone. The `ui-components` spec gains the requirement.

### 7. The session list's title (`remote-protocol`, `server/core/agents.rs`, `server/cli.rs`, `src/picker/sessions.rs`; decided by the implementer, flagged)

- **The field.** `AgentInfo.title: Option<String>`, additive within protocol 4 and left out when `None`. `Agent::info` sets it from the transcript's conversation in every state but adoption, so a stopped agent's session still lists its title. It goes in `AgentInfo` rather than at the top level of `SessionInfo` because only agent sessions have one. `SessionInfo.title` stays the terminal's OSC title, which the agent sessions leave empty.
- **`brindle-remote list`** puts `agent: <activity> · <title>` in the title column (`agent: done · Hello.txt file creation`), or `agent: <activity>` untitled. The title is already one line with no tab (decision 3 of `agents-session-title`), so the columns stay tab-separated. `--json` prints the field.
- **The sessions palette** labels an agent row `agent · <status> · <title>`, or `agent · <status>` untitled. The detail is unchanged (command, directory, age). The row's filter then matches the title, and the e2e filter on `agent` still finds every agent row. *Not done:* the profile's name in the row. The command names the agent already, and the `profile` field is set only by Brindle's own launches (flag 4).

### 8. Renaming a tab renames its conversation (decided by the implementer, flagged)

The Claude and Codex captures advertise `sessionCapabilities.title`, and the schema settles the method's shape, so the rename is sent. No capture shows an adapter taking it, so the design doesn't rely on the agent echoing the title in a `session_info_update`. Capture request 1 confirms how the adapters behave.

**Confirmed by capture request 1 (2026-11-29).** `claude-agent-acp-0.113.0-set-title.log` and `codex-acp-2.12.1-set-title.log` both take `session/set_title`. Each sends a `session_info_update` with the new title, then answers `{"result": {"title": STORED}}`. Codex sends the update again after the answer. Both normalise the title: `"  padded   title  "` is stored and answered as `padded title`, trimmed and with its inner runs collapsed, which `session_title` would make of it anyway. `session/list` then lists the conversation under the new title. Neither agent replaced the title on the next turn. The reducer's replay tests play both captures with the renames sent through `Command::SetTitle`, and a copy with the agents' updates after the first rename left out, so the answer alone names the conversation.

- **The capability** (`acp/v1/decode.rs`). `initialize_result` reads `agentCapabilities.sessionCapabilities.title` from the raw JSON: an object offers it, and anything else (absent, `null`, another type) doesn't. That is `Initialized::retitle: bool`, then `Greeting::retitle`, then the `retitle` of each `Conversation` that `ready` builds (decision 1). So the client knows, with no new event, whether a rename can reach this agent. A new agent run's greeting replaces it.
- **The message** (protocol 4, amended). `AGENT_SET_TITLE { req, session, title }` is `MSG_AGENT_SET_TITLE` = 30, `ToCore::AgentSetTitle(AgentSetTitle)`. It was 25 until the rebase onto `main` (2026-11-29), where 25 is retired and 26–29 are the attachment and upload messages. It joins `policy::AgentRequest` (`SetTitle`, named `AGENT_SET_TITLE`) for the refusal by name below protocol 4. The core makes it an `AgentCommand` carrying `reduce::Command::SetTitle { title }`. Protocol transcripts pin its encoding, and it joins the protocol's fuzzing.
- **Checked before anything is sent** (the reducer's reply, answered `OK` or `ERROR`):
  - `Refused::NotReady`: any phase but `Ready`.
  - `Refused::TitleNotOffered`: the conversation's `retitle` is false.
  - `Refused::NoTitle`: the title cleans to nothing.
  - `Refused::TitleBusy`: an earlier `session/set_title` is unanswered, as `OptionBusy`.
  - The title is cleaned by `session_title` (one line, at most 256 characters). One equal to the conversation's title is `OK` with nothing sent.
- **The request out** is `Request::SetTitle { id, session, title }`, which v1 encodes as `session/set_title`. Its purpose is `Purpose::SetTitle { title }` in `Rpc`'s outgoing requests. Like `Purpose::SetOption` the purpose isn't checkpointed but its id is (`Moment::BeforeRequest`), so a late answer after a core restart is an unknown id and ignored.
- **The answer.** `Dialect::set_title_result(&Value) -> Result<Option<String>, BadParams>` reads the answer's `title` by hand: a string is the stored title, and anything else is `None`, which takes the title that was sent. The reducer cleans it with `session_title` and, when it differs, emits the conversation with it. An error answer, or an answer that is neither an object nor `null` (`null` is read as an empty answer, as the resume and load answers are), adds a warning notice to the log: "the agent didn't rename the conversation to TITLE: MESSAGE".
- **The client.** The rename prompt's submit (`Workspace::rename_tab_at`), when it sets a manual title, passes it to the tab's active zone (`ZoneTreeView::retitle_active`). An agent zone's `Agent::retitle` sends it through `Requests::set_title` (`Sent::SetTitle`) only when `ChatModel::retitle(title)` (pure) says to: the agent is ready, its conversation has `retitle`, and the title differs from the conversation's. A server refusal is `Replied::TitleRefused`, shown on the window's notice line as an option refusal is. An unsent request (link down) changes nothing visible, since the tab already reads the new name.
  - Clearing a tab's manual title sends nothing: ACP has no way to unset a title.
  - A restored tab's manual title sends nothing: the agent was told when it was given.
- **Which zone.** Only the active zone, the one whose title the tab showed. A tab with two agent zones names one conversation, not both.
- **Later titles.** The schema asks an agent not to replace a title it was given. If one does, the conversation takes the agent's title, which the session list then shows, while the tab keeps its manual title as now (`Agent zone title`).

### 9. The dump (`testing R2`)

```
--- usage used=29754 size=400000 percent=7 level=normal label="Context 7% · 29.8k/400k"
--- usage used=43983 size=1000000 percent=4 cost=0.2040919 currency="USD" level=normal label="Context 4% · 44k/1M · $0.20"
--- session-info updated="2026-11-28T19:06:34.589Z" info={"_meta":{"codex":{"threadStatus":{"type":"idle"}}}} usage={"_meta":{"_claude/model":"claude-sonnet-5-5"}} omitted=1
```

- The line comes after the `--- option` lines and before the first `--- entry`, whenever the zone has usage or a cost. `percent=none` with a size of 0. `wait_text` holds it, so `--wait-for 'level=high'` works.
- With a cost (decision 15), `cost=AMOUNT currency="C"` comes before the level; a cost with no usage prints without `used`, `size` and `percent`.
- `--- session-info` (decision 14) follows it whenever the agent said anything of the session beyond its title, usage and cost: `updated=` for `updatedAt`, then the raw maps as compact JSON with every object's keys in order (`info=` from `session_info_update`, `usage=` from `usage_update`), then `omitted=N` when the bound left keys out. Each part is left out when empty.
- CLAUDE.md's dump paragraph and `command-line`'s "Usage in the dump" requirement describe it.
- The sessions palette's rows already print in the dump (`--- palette list …` then its rows), so the listed title needs no new line.

### 10. Failures (`railway R5`, `R6`, `R8`)

- An unreadable `usage_update` loses only itself (decision 2).
- A rename refused by the server: `ERROR`, shown on the notice line; nothing changes.
- A rename the agent refuses: a warning notice in the conversation; the title stays.
- A rename in flight when the agent stops: forgotten with the agent's other requests (`Rpc::close`). A rename sent to a ready agent that doesn't offer it: refused, though the client never sends one.

### 11. Restarts, crashes and upgrades (`process R1`–`R3`, `R12`)

- **Core restart:** usage and `retitle` are in the checkpointed log's conversation, or in the agent's output fed again on adoption. The greeting's `retitle` is in the checkpoint's phase. A rename in flight is lost with its purpose, and the conversation shows the old title until the agent sends one (the tab reads the manual title anyway).
- **Brindle crash or quit:** a reattach replays the conversation with its usage and title. Nothing is kept in Brindle's state file beyond the tab's manual title, as now.
- **Upgrade:** the next core reads the same format 2. `greeting_value` gains `"retitle": true`, left out when false, so a checkpoint written before this change decodes with it false (checkpoint-deltas decision 4: a few bytes inside `phase`, written whole in every record).
- **Versions that meet:** only unreleased builds carry protocol 4 (Context). A core from before this change sends no usage, no `retitle` and no listed title, so the zone shows no note and a rename sends nothing. A Brindle from before it ignores the fields and never sends message 30. Even after a release, the fields would be allowed optional additions within protocol 4 (`process R5`). The new message would then need a new version, but protocol 4 is amended here because it hasn't shipped.
- **Tests that pin it** (`process R6`):
  - transcript: `transcript/tests/events.rs` with `conversation-usage.json`, `conversation-retitle.json` and the unchanged fixtures; the replay property test and `fuzz.rs` with usage and `retitle`;
  - protocol: `remote-protocol/tests/transcripts.rs` with `client-agent-set-title` and a listed agent's title, and the older fixtures byte for byte;
  - checkpoint: a round trip with usage, `retitle` and a rename in flight, and a pinned base from before this change decoding with `retitle` false.

### 12. Tests

- **Unit:**
  - `v1::decode` over every captured `usage_update` and `initialize`, and malformed usages; `v1::encode` of `session/set_title`; the answer read with and without `title`;
  - the reducer: usage applied, repeated, before a conversation, for another session, during a muted load, and kept or dropped by `ready`; every rename refusal, the request out, the answer, the agent's error, busy, and a stop with a rename in flight;
  - `usage_note`'s labels and levels (0, 1, 950, 9,449, 29,754, 258,400, 1,048,576, exactly 80%, just under, over the size, a size of 0, `u64::MAX`);
  - `ChatModel::retitle`'s decision and the dump line; `session_row` and `list_line` with a title; `PromptInput`'s note.
- **Captures:** the replay test asserts each agent's last usage (Codex, Copilot, Antigravity, Claude).
- **Real roles** (`remote-agent/tests/agents.rs` with the fake ACP agent): usage reaches the client and survives a SIGKILLed core; a rename reaches the agent as `session/set_title` and its answer titles the conversation, which `LIST` then carries. `manage.rs`: `brindle-remote list` shows a titled agent session's title.
- **E2E** (`tests/e2e/cases/agent.rs`, each `needs_fake_agent()`, gated with `Gate`):
  - `agent-usage`: the note follows two updates, turns high at 85%, and comes back on a relaunch that reattaches;
  - `agent-session-rename`: a rename reaches an agent that offers it, and the detached session's palette row reads the title; an agent that doesn't offer it gets nothing.
- **Added with decisions 14–17:**
  - decode: every captured `session_info_update` and `usage_update`, in every capture list, written back from what was decoded is the update as sent; the inventory's keys are all seen; odd-typed titles, times and costs are kept raw;
  - reduce (`info.rs` and the capture replays): the merge by key and by `_meta` namespace, the bound and its count, typed times and currencies; a set-title answer's normalised title taken with the agents' later updates left out; Codex's thread status alone keeping the title and replaced whole when idle; Claude's update without a cost keeping it, and a model-only `_meta` keeping the rate limits; `updatedAt` kept through a rename's update without one; every key of each of the six new captures kept at its last value with nothing omitted; `null` clearing a cost or a time; a resume keeping the details and a new session starting without;
  - checkpoint: the details round trip in a base and in a segment;
  - transcript: `conversation-details.json`, the raw maps treated as data by the unknown-field and unknown-value tests, and the fuzzer generating details;
  - protocol: `client-agent-list-updated` and `updated_at`'s encoding;
  - client: `cost_label`, `session_note`, the dump's usage and session-info lines, and the palette row's update time;
  - e2e: `agent-usage` with a cost, Claude's and Codex's `_meta`, the cost kept across an update without one and the lines after a relaunch; `agent-session-rename` with the palette's `updated 1970-01-01`.
- **Manual:** the note's look and its warning colour in brindle-light, brindle-dark and solarized-dark, at a large profile font size, and beside a real agent's options; a real Claude and Codex conversation renamed from Brindle, shown under the new name in the agent's own conversation list (Agent Conversations…).

### 14. Every key of `session_info_update` and `usage_update` is kept (`types R1`, `R10`; `railway R5`; added 2026-11-29, decided by the implementer, flagged)

The user asked that every bit of information in these updates be kept, whether the spec defines it or not.

**The inventory.** Every key, `_meta` included, of every `session_info_update` and `usage_update` in `remote-agent/tests/fixtures/acp/` (with the six logs from `origin/capture/session-info`) and on every `origin/capture/*` branch. No update in any capture has a params-level `_meta` (beside `sessionId` and `update`).

| Update | Key | Type and values seen | Agents | Kept as |
| --- | --- | --- | --- | --- |
| `session_info_update` | `title` | string | Claude, Codex, Copilot, Antigravity | `Conversation.title` (as before) |
| `session_info_update` | `updatedAt` | ISO 8601 string | Claude, Copilot | `SessionDetails.updated_at` |
| `session_info_update` | `_meta.codex.threadStatus.type` | `"active"`, `"idle"` | Codex | `SessionDetails.info["_meta"]["codex"]` |
| `session_info_update` | `_meta.codex.threadStatus.activeFlags` | `[]`, `["waitingOnApproval"]`; absent when idle | Codex | the same |
| `usage_update` | `used`, `size` | integers | all | `Conversation.usage` (as before) |
| `usage_update` | `cost.amount`, `cost.currency` | number, `"USD"` | Claude | `SessionDetails.cost` |
| `usage_update` | `_meta._claude/model` | string | Claude | `SessionDetails.usage["_meta"]["_claude/model"]` |
| `usage_update` | `_meta._claude/origin.kind` | `"human"` | Claude | `…["_claude/origin"]` |
| `usage_update` | `_meta._claude/rateLimit.{status, resetsAt, rateLimitType, utilization, overageStatus, overageDisabledReason, isUsingOverage, overageEnabled, surpassedThreshold}` | strings, numbers, booleans | Claude | `…["_claude/rateLimit"]` |
| `usage_update` | `_meta._claude/rateLimit.unifiedWindows.{five_hour, seven_day}.{utilization, resetsAt, status, surpassedThreshold}` | numbers, strings, booleans | Claude | the same |

Claude sends a different `_meta` subset in each update of a turn: the model alone, then the rate limits, then the origin with the model and the cost on the turn's last.

**The types** (`brindle-transcript`):

```rust
pub struct Conversation { …, #[serde(default, skip_serializing_if = "SessionDetails::is_empty")] pub details: Box<SessionDetails> }
pub struct SessionDetails {
    pub updated_at: Option<String>,          // `updatedAt`
    pub cost: Option<Cost>,                  // `usage_update`'s `cost`
    pub info: Map<String, Value>,            // every other key of `session_info_update`, as sent
    pub usage: Map<String, Value>,           // every other key of `usage_update`, as sent
    pub omitted: u64,                        // keys the bound left out, in all
}
pub struct Cost { pub amount: serde_json::Number, pub currency: String }
```

Each part is left out of the encoding when empty, so every earlier `conversation-*.json` fixture encodes byte for byte; `conversation-details.json` is added. The details are boxed so the enums that carry a conversation stay small (clippy's `large_enum_variant`).

**Decoding** (`acp/v1/decode.rs`). `session_info_update` becomes `InfoUpdate { title: Patch, updated_at: Patch, rest }` and `usage_update` becomes `UsageUpdate { usage, cost: Patch<CostForm>, rest }`. `rest` holds every key but `sessionUpdate` and the ones typed, as sent. A typed key of another JSON type stays in `rest`: a numeric `title` or `updatedAt`, or a `cost` that isn't exactly `{amount: number, currency: string}`. `null` clears a typed field, and an absent key keeps it. A malformed `used` or `size` is still a malformed update (decision 2). A capture test writes every captured update back from what was decoded and gets the update as sent.

**The merge** (`acp/reduce/info.rs`). Each of `rest`'s keys replaces the kept value of that key. `_meta` merges by namespace instead: each of its keys (`codex`, `_claude/model`, `_claude/rateLimit`) replaces its own value whole. So Claude's later update naming only the model keeps the rate limits an earlier one gave. Codex's idle status, which has no `activeFlags`, drops the active status's flags. A `_meta` that isn't an object replaces the kept one. An absent key never clears a kept one. `null` sent for an untyped key is kept as `null`.

**Bounds** (`acp/limits.rs`). Each raw map is at most `DETAILS_LIMIT` (16 KiB) encoded. A key, or a `_meta` namespace, that would take the map past it is left out, the kept value stays, and `omitted` counts it. A typed `updatedAt` is at most `MAX_UPDATED_AT` (64) bytes with no control character, and a typed currency at most `MAX_CURRENCY` (16). One past either is kept raw, in the map, under its own key. `CONVERSATION_EVENT`, the conversation event's bound with every part full, is checked against `MAX_EVENT` at compile time and in the limits test.

**Where it lives.** It is the conversation's, as the title and usage are (decision 1). So the replay, the page, the checkpoint's log (base `log` and segment `events`, always written in full, as `agents-checkpoint-deltas` decision 4 classes the log's events) and the client carry it with no new event or checkpoint field. `ready` keeps it across a restart of the same ACP session, and a new session starts with none. An update emits the conversation only when something changed, so Claude's repeats send nothing.

### 15. The session's cost is shown (reverses decision 4; flagged)

- **Why now.** `claude-agent-acp-0.113.0-usage-cost.log` sends `0.1044066`, `0.1983884` and `0.2040919` USD on its three turns' last updates. The set-title capture sends `0.1640485` then `0.258066`. Each turn's figure includes the turns before it, so the amount is the session's to date, as ACP defines it. The 0.112 list capture's falling figures came from a version that predates this.
- **What it reads.** `cost_label`: US dollars as `$0.20`, rounded to the cent, and a positive amount under half a cent as `<$0.01`. Any other currency is shown as `0.20 EUR`. `session_note` appends it to the usage's note, `Context 4% · 44k/1M · $0.20`, or shows it alone when the agent gave no usage. The cost never warns: the level is the usage's.
- **Kept across updates.** Only a turn's last `usage_update` carries the cost, so an update without one keeps it (decision 14). `null` clears it.

### 16. When the conversation last changed, in the sessions palette (flagged)

`AgentInfo.updated_at: Option<String>` is additive within protocol 4 and left out when `None`; `Agent::info` sets it from the conversation's details. The sessions palette's agent row adds it after the title as `updated 5 minutes ago`, read by the conversations palette's own `ago` (`just now`, minutes, hours, `yesterday`, a date). A time that doesn't parse shows nothing. The transcript `client-agent-list-updated` pins the encoding. `brindle-remote list` doesn't print it (its columns are fixed), but `--json` does.

### 17. The rest is shown only in the dump (flagged)

Codex's `threadStatus` (`active`, with `waitingOnApproval` while a permission waits) repeats what Brindle already shows from its own turn and permission state, so the GUI doesn't show it. Claude's model, origin and rate limits are kept but not shown; a footer item for the model or the rate limit is a follow-up candidate. All of it prints in the dump's `--- session-info` line (decision 9).

### 13. Choices the user didn't make (flags; after decisions 14–17, which it lists too)

Each is decided by the implementer, flagged.

1. Usage is a field of `Conversation`, not a new event kind (decision 1). **Recommended:** no new kind, and a new session drops it by construction.
2. ~~Cost is neither kept nor shown (decision 4).~~ Reversed by flag 8: the 0.113 captures show it cumulative.
3. Usage shows at the end of the footer row as `Context 7% · 29.8k/400k`, warning from 80%, with no notice or notification (decision 5). **Recommended.**
4. The listed title is `AgentInfo.title`, and the palette row reads `agent · <status> · <title>` with no profile name (decision 7). **Recommended:** the command already names the agent.
5. A rename is sent with `session/set_title` to the renamed tab's active agent zone, only when the agent advertises the capability and is ready. The answer's title is the conversation's, and clearing a manual title sends nothing (decision 8). **Recommended**, pending capture request 1.
6. A message number for the rename, 30 (25 until the rebase; 25 is retired on `main`), in protocol 4 amended (decision 8). **Recommended:** protocol 4 is unreleased.
7. Every key of both updates is kept: the known ones typed, the rest as sent, merged by key, and `_meta` by namespace, each raw map bounded at 16 KiB with what is left out counted (decision 14). **Recommended:** nothing the agent says is lost, and a namespace replaced whole drops a stale part of it, such as Codex's `activeFlags`.
8. The cost shows after the usage in the footer note, `· $0.20`, or alone; it never warns (decision 15). **Recommended:** Claude 0.113's cost is the session's to date, as ACP defines it.
9. `updatedAt` shows in the sessions palette's agent row as `updated 5 minutes ago`; nowhere else (decision 16). **Recommended.** The brief said "the conversations palette"; that palette already shows `session/list`'s own `updatedAt`, so the session list's row is the place that lacked it.
10. Codex's thread status and Claude's model, origin and rate limits are kept and shown only in the dump (decision 17). **Recommended:** the thread status repeats Brindle's own turn state; the model and rate limits are a follow-up candidate for the footer.

## Risks / Trade-offs

- Claude's `size` flips between 400k and 1M within a turn, so the share jumps → the note shows both numbers, so the jump reads as the agent's.
- A usage update re-sends the whole conversation → a few hundred bytes per update, a kilobyte per Codex turn; equal usages send nothing.
- An adapter may advertise `title` and then refuse or ignore `session/set_title` (the method is unstable) → a refusal is a notice; an ignored title leaves the conversation as the agent says. Capture request 1 checks Claude and Codex.
- A user renames a tab while its agent is stopped → nothing is sent, and the agent keeps its own title; the tab reads the manual one. Renaming again once the agent is ready sends it.

## Migration Plan

Nothing to migrate. Sessions started before this change have conversations without usage and `retitle`. They pick up usage from the agent's next `usage_update`, and `retitle` from the agent's next start.

## Capture requests

Both were answered on 2026-11-29 by `origin/capture/session-info` (decisions 8 and 15). No further capture is needed for what this change keeps or shows.

1. **Claude (claude-agent-acp 0.112 or later) and Codex (codex-acp 2.12 or later), each:** `initialize`, `session/new`, one prompt to let the agent title the conversation, then `session/set_title` with `{"sessionId": …, "title": "Renamed by Brindle"}`. Then a second prompt, then `session/list`. Record the answer to `session/set_title` (or its error), every `session_info_update` after it, and whether `session/list` lists the conversation with the new title. A second `session/set_title` with `"  padded   title  "` shows any normalisation.
2. **Any agent that sends `cost`, over at least two turns:** whether the amount is cumulative. With Claude, the existing captures say it isn't.
