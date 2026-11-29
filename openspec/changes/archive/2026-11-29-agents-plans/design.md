# Design

## Context

See proposal.md for why. Facts this design rests on, from the code on `feat/agents-profiles` (2026-11-25), the stacked designs, the pinned schema crate and the captured agent traffic:

- **The reducer drops plans today.** `wire.rs` maps `plan` (and every kind it doesn't name) to `Update::Ignored`; `Entry` has no plan kind; `initialize` advertises no plan capability.
- **No capture holds a plan.** `remote-agent/tests/fixtures/acp/` are short tasks of one edit or command, and none contains `plan`, `plan_update` or `plan_removed`. Task 1.1 captures a task of several steps from each agent we can run, before the mapping is written.
- **ACP v1** (schema crate 1.22.0, `v1/plan.rs`): `plan { entries }`, where "the Agent MUST send all entries with their current status" and "the Client MUST replace the entire checklist with each update"; an entry is `{ content, priority: high | medium | low, status: pending | in_progress | completed }`. Also `plan_update { plan }`, where the plan is `{ type: "items", planId, entries }` or `{ type: "markdown", planId, content, path? }` and replaces the whole plan with that id "even if its type changes", and `plan_removed { planId }`, which a client "MUST ignore" for an unknown id. An agent "MUST NOT send" the last two unless the client advertised `clientCapabilities.plan`.
- **ACP v2** (Preview): only `plan_update` and `plan_removed`; statuses add `cancelled`; priorities and statuses accept unknown values; display strings such as an entry's content may be Markdown.
- **The stacked changes:** `agents-tool-content` gives the `Dialect` seam, `acp/forms.rs`, and the `[agent]` config table with `tool_details`; `agents-commands` keeps commands and options as session state with whole-list events, which this change follows; `agents-markdown` gives `src/agent/markdown.rs::render` and `brindle-ui`'s `Response`, and says plans would need a new event kind.
- **From the stack's session (2026-11-25):** `agents-session-recovery` folds an agent's replayed updates into the log again, so kept plans must not double; `agents-log-paging` pages whole entries, so state outside entries must be sent on every attach.

## Goals / Non-Goals

**Goals:**
- A user sees, at a glance and without scrolling, how far a task of several steps has got.
- One form of Brindle's own for both ACP forms of a plan, filled inside each version's module.
- The server keeps plans, so a restored or reattached zone has them.
- A plan the agent has stopped keeping up can be put away by the user, and stays away.
- No new keyboard stop, and no change to a requirement another stacked change modifies.

**Non-Goals:** editing a plan or steering the agent through it; a plan as a conversation entry, and a history of its states; opening a Markdown plan's file; notifications for steps; plans in the sessions palette or a tab's title; a setting per profile; bringing a dismissed plan back by hand; clearing a plan automatically. No state file.

## Layer map

Refreshed at implementation (2026-11-29), flagged: the review remediation (#157) split the modules this table named, so each row names today's file (decision 12).

| Part | Kind | Crate and module |
| --- | --- | --- |
| `Plan`, `PlanBody`, `PlanItem`, `ItemStatus`, `Priority`; `Event::Plan`, `Event::PlanRemoved` | pure, shared contract | `brindle-transcript`, `transcript/src/event.rs` |
| The transcript's `plans`, the fold, replay and pages | pure, shared contract | `transcript/src/{lib, fold, page}.rs` |
| `AGENT_DISMISS_PLAN` (66) | wire | `brindle-remote-protocol`, `remote-protocol/src/client.rs` |
| The forms: `PlanChange::{ Set, Removed, Unreadable }` | pure, plain data | `brindle-remote-agent`, `acp/forms.rs` |
| ACP v1: `plan`, `plan_update`, `plan_removed`; the plan capability | pure | `acp/v1/{decode, encode}.rs` |
| Keeping, bounding and dismissing plans | pure | `acp/reduce/plans.rs` (new), called from `acp/reduce/{mod, lifecycle}.rs` |
| `PLANS_LIMIT`, `MAX_PLAN_ITEMS`, `PLAN_TEXT`, `PLAN_EVENT` and their rows | pure | `acp/limits.rs` |
| The dismissed records in the checkpoint | pure | `acp/checkpoint/{mod, state}.rs` |
| `plan_summary`, the block's parts, open state | GPUI-free model | `brindle`, `src/agent/model/plan.rs` (new), `model/{mod, change}.rs`, `src/agent/shared.rs` |
| The dump lines | GPUI-free model | `src/agent/model/dump.rs` |
| `[agent] plan_details` | pure (boundary parse) | `brindle`, `src/config.rs` |
| The block above the prompt input, the actions | shell (entity) | `src/agent/view.rs`, `src/agent/mod.rs`, `src/actions.rs` |
| `Plan` | component | `brindle-ui`, `ui/src/components/plan.rs` (new) |

No crate reference and no closed dependency list changes (`ports R1`, `R3`).

## Decisions

### 1. Brindle's own form (`types R1`, `R2`, `R7`)

```rust
pub struct Plan { pub id: String, pub body: PlanBody }
pub enum PlanBody {
    Items { items: Vec<PlanItem>, omitted: u32 },                    // `omitted`: decision 12
    Markdown { text: String, path: Option<String>, cut: bool },      // `cut`: decision 12
}
pub struct PlanItem { pub text: String, pub status: ItemStatus, pub priority: Priority }
pub enum ItemStatus { Pending, InProgress, Completed, Cancelled, Other { name: String } }
pub enum Priority { High, Medium, Low, Other { name: String } }
```

- **A plan is a checklist or a text, never both**, as ACP's two types are. A plan with no path has `None`.
- **`Cancelled` and the two `Other`s** are values v1 never sends. They are in the form now because protocol 4 can still be amended (decision 3) and v2 will need them.
- **The unnamed plan's id is the empty string.** v1's `plan` has no id, and an id an agent gives is never empty (an empty `planId` is left out as unreadable), so the two can't collide.
- **Plans are session state, not log entries**, like the queue slot, commands and options: the transcript holds the current plans, each whole. A plan's text isn't history; what the agent did is in the tool rows.

### 2. The two ACP forms (`acp/forms.rs`, `acp/v1/`)

| ACP v1 | Form |
| --- | --- |
| `plan { entries }` | `PlanChange::Set` of the plan with id `""`, as `Items`; with no entries, `Removed { id: "" }` |
| `plan_update` of `type: "items"` | `Set` of that id, as `Items` |
| `plan_update` of `type: "markdown"` | `Set` of that id, as `Markdown` with its `path` |
| `plan_update` of another `type` | nothing, counted in one notice |
| `plan_removed { planId }` | `Removed { id }` |

- Entries are decoded one by one from the raw JSON, as tool content is, so an unreadable entry loses only itself.
- **The capability.** The v1 module's `initialize` advertises `clientCapabilities.plan: {}`, so a v1 agent may send the newer form. An agent that sends both forms simply has two plans, the unnamed one and its named ones; task 1.1 says whether any agent does (none does: Claude switches to `plan_update` when advertised, decision 13).
- **ACP v2** (for `agents-acp-v2`): `plan_update` and `plan_removed` map as above; `cancelled` and unknown statuses and priorities fill the values decision 1 already has; there is no unnamed plan.

### 3. Events, the fold and replay (`brindle-transcript`; `process R4`–`R6`)

```rust
Event::Plan { plan: Plan }           // the plan with this id, whole: added, or replacing the one held
Event::PlanRemoved { id: String }    // nothing when no plan has the id
```

- Both are upserts or removals by id, so applying one twice gives the same state. That is what makes `agents-session-recovery`'s muted replay harmless: an agent replaying its conversation resends plans, which replace themselves.
- `Transcript` gains `plans`, in the order they were first set; `replay()` sends one `Plan` each after the agent's state, on every attach, whatever page of entries `agents-log-paging` sends with it; `fold(replay(t)) == t` gains them. No fold error is possible beyond decoding.
- The core sends an event only when a plan differs from the one it holds (agents resend them).
- **Bounds** (`railway R5`), applied by the reducer before the event. **The number of plans isn't limited** (the user's decision, 2026-11-25). The server still must bound what an agent can make it hold (`process R9`), so the limit is on their size together: `PLANS_LIMIT` = 4 MiB of plans a session, counted as they are encoded, the dismissed ones' records included; a plan that would pass it isn't kept, with a notice. That is room for dozens of the largest checklists and thousands of ordinary ones. Each plan: `MAX_PLAN_ITEMS` = 256 items a plan, later ones dropped and counted; an item's text bounded at 1 KiB; `PLAN_TEXT` = 64 KiB of Markdown, its end dropped with a mark; a path bounded as titles are; ids bounded as tool call ids are; every text cleaned. One plan therefore fits one event under `TEXT_CHUNK`'s frame.
- **Versions.** Client protocol 4 is unreleased and amended, as `agents-tool-content`'s decision 8 says: two event kinds, new `tests/fixtures/v4/` files and none edited. The checkpoint is format 2 (`agents-log-paging`), amended: plans travel as events in its base and segments, and the dismissed records are in its state; one from before this change decodes with none (decision 11).

### 4. When a plan goes (`acp/reduce.rs`; the user's decision, 2026-11-25)

Brindle never clears a plan on its own: not when a turn ends, not when every item is done, not when the next prompt is sent. A plan goes in two ways.

- **The agent removes it:** a `Removed`, or v1's `plan` with no entries.
- **The user dismisses it.** Agents often stop updating a plan, leaving steps unchecked that were done, and v1's unnamed plan can't be withdrawn at all, so the user needs a way to put one away.
  - **`AGENT_DISMISS_PLAN { req, session, plan }`**, a new client message of protocol 4 (amended; 66, the next free number, decision 12), `plan` being an id, or absent for every plan the session holds. Answered `OK`, or `ERROR` (`NoSuchPlan`, `NotAnAgentSession`). It is answered whatever the agent's state, a stopped agent included, since it changes only what the server holds. Fixtures pin it and it joins the protocol's fuzzing.
  - **The server removes the plan** from the session's state and tells attached clients (`PlanRemoved`), so it is gone for every client and after a restart. The agent isn't told: ACP has no message for it.
  - **Dismissed until the agent changes it.** The server remembers each dismissed plan beside the session's state (`dismissed: id → Plan`, counted within `PLANS_LIMIT`, in the checkpoint). A plan the agent sends that equals the one dismissed under its id is ignored; one that differs is kept and shown again, and the record is dropped. So a stale plan an agent keeps resending stays away, and real progress brings it back. A removal by the agent drops the record too.
- This is also what keeps `agents-session-recovery`'s replay quiet: an agent replaying its conversation resends the plans it had, and one the user dismissed is equal to its record.

### 5. The chat model (`src/agent/model.rs`, GPUI-free; `fcis R1`, `R5`)

- **`plan_summary(plan) -> Summary`** (pure): for a checklist, how many items are done (`Completed`), how many there are, and the text of the first `InProgress` item, else of the first `Pending` one, else nothing; for Markdown, its first heading's text, else its first line.
- **Open state.** `plan_open: Shown` from `[agent] plan_details` (closed by default), flipped by hand for the zone as a whole and kept until the zone closes; `set_plan_policy` applies a reload to a zone the user hasn't flipped. Returns what the view must redraw; the plan block isn't part of the scrolled conversation.
- **Parts.** A checklist's items, each with its status and priority and its text rendered by `markdown::render` (under `catch_unwind`, as messages are); a Markdown plan's blocks, with its path as a muted line. The dropped-items count and the cut mark are lines of the block.
- **Several plans** are listed in the order they were set, each with its own summary line; one open state covers them all.

### 6. The zone and `brindle-ui` (`ports R2`)

- **Where.** Between the conversation and the prompt input, above the queue row, shown only while the session has a plan. It doesn't scroll away with the conversation.
- **`Plan`** (new, plain data in): a trigger line with a chevron, a label, a progress count (`3 of 7`) and a current step cut to one line; when open, its items below, each a status mark (an empty circle for pending, a half-filled circle for in progress, which doesn't move, a check for completed, a struck dash for cancelled), the text, and an accent mark before a high-priority item. A completed or cancelled item's text is muted. Status is never colour alone. The open list is at most 12 rem tall and scrolls within itself. A press on the trigger asks the owner to flip it. It takes no focus.
- **`toggle_agent_plan`** ("Toggle Agent Plan", no default key), handled only by `AgentView`, listed only while the session has a plan.
- **Dismissing.** Each plan's trigger line has a small dismiss mark at its end, pressed with the pointer, which asks the server to dismiss that plan. `agent_dismiss_plan` ("Dismiss Agent Plan", no default key) dismisses every plan the zone shows, and is listed only while the session has one. The plan goes from the zone when the server says it is removed, not before; a refusal shows on the window's notice line.
- **`[agent] plan_details`**: `"closed"` (the default) or `"open"`, decoded into `Shown` beside `tool_details`; another value is an invalid config.
- No keyboard stop is added: "Keyboard path through an agent zone" is unchanged.

### 7. The dump (`testing R2`)

```
--- plan id="" kind=items done=3 total=7 open=no current="Run the tests"
--- plan-item plan="" index=0 status=completed priority=medium "Read the failing test"
--- plan id="design" kind=markdown open=no title="Migration" path="/p/PLAN.md" "# Migration\n…"
```

`--- plan` lines, each followed by its `--- plan-item` lines whether open or closed, come after the `--- agent` line (and after `agents-commands`' option lines and `agents-session-info`'s `--- usage` and `--- session-info`, decision 12). `current` is left out when no item is in progress or pending, `path` when there is none; `omitted=N` and `cut=yes` are added when set (decision 12). Status is `pending`, `in-progress`, `completed`, `cancelled` or `other:NAME`; priority likewise. `wait_text` holds them, so `--wait-for 'done=7 total=7'` works.

### 8. Failures (`railway R6`, `R8`)

- An entry or a plan that can't be read, an unknown plan type, a plan past the size the session's plans may reach together, items past the bound: left out, one notice in the conversation saying what and how many.
- A Markdown render panic: the plan's text as plain text, as for messages.
- A `PlanRemoved` for an id not held: nothing, as ACP requires.

### 9. Restarts, crashes and upgrades (`process R1`–`R3`, `R12`)

Plans are in the session's checkpoint, so a core restart and an upgrade keep them, and a restored zone shows them from the replay. A plan update lost in a restart shows the last plan checkpointed until the agent sends the next. A Brindle crash loses only the zone's open state.

### 10. Tests

- **Unit:** the fold and replay over both events, twice-applied events, and `fold(replay(t)) == t`; `v1::decode` over each form, an unreadable entry, an empty `planId`, an unknown type, and the captures of task 1.1; `v1::encode`'s capability; the reducer's bounds, equal plans emitting nothing, a finished plan kept through a turn's end and a new prompt, each dismissal case, and decision 11's cases (a stop, a continue of the same conversation, a new conversation, a load's replay); `plan_summary` for each case; the dump lines; the config key.
- **Captures:** task 1.1, and the replay test asserting each agent's plans.
- **Real roles** (the fake ACP agent): a plan reaches an attached client and each update replaces it; a restart keeps it; a finished plan survives a new prompt; a dismissal reaches every client, stays after an unchanged resend and a restart, and ends when the agent changes the plan.
- **E2E:** `agent-plan-progress`, `agent-plan-markdown`, `agent-plan-dismiss`, `agent-plan-restore`, `agent-plan-settings`.
- **Manual:** a pointer press on the trigger; scrolling a long open plan; a real agent's plan on a task of several steps.

### 11. The built agent stack (refresh, 2026-11-26)

This design was written before `agents-session-recovery`, `agents-login`, `agents-session-title`, `agents-zone-attention`, `agents-zone-theme-scope` and `agents-log-paging` were built. What they change here, each a decision of this design from now on:

- **Plans belong to the conversation, as its title does** (`agents-session-title`). An agent zone now outlives its agent. A plan is about the task, not the process, so the session's plans and dismissed records stay when the agent stops, and stay through a Continue that takes up the same ACP session (`session/resume`, `session/load`) and through a terminal login's restart. They are dropped, each with its `PlanRemoved`, when the zone's session starts a new ACP session, which has no plans yet. This differs from `agents-commands`' lists, which are the running agent's and are emptied when it stops.
- **A load's replay.** During `session/load` the agent replays its conversation, plans among it. As a replayed title is, they are state, not log: they apply whether the replay is muted or shown, and aren't counted among the muted updates. Each is an upsert, so the replay ends with the plans the agent last had; a replayed plan equal to a dismissed record is ignored (decision 4), so a Continue doesn't bring a dismissed plan back. An attached client may see earlier states of a plan pass during the replay.
- **The checkpoint is format 2** (a base and appended segments). `Plan` and `PlanRemoved` are log events: in the base's log as `replay()` emits them, and in a segment's `events`. The dismissed records are a state field. Refreshed at implementation, flagged: under `agents-checkpoint-deltas` decision 4 a field that can reach 4 MiB isn't written whole in every record, so a segment writes `dismissed` only when it changed since the last record, as `methods` is (decision 12). They count within `PLANS_LIMIT`, so a record can't pass 4 MiB of them; in practice a session has dismissed a few kilobytes, and a segment that grows past the base makes the core write a whole checkpoint, as `agents-log-paging` already rules.
- **Pages.** Plans are state outside the entries, so `Transcript::page` emits them where `replay()` does, after `Agent` (and after `agents-commands`' lists), in every page and outside the page's budget. A fetch carries entries only. With the largest plans a session may hold, an attach carries up to 4 MiB beside its 256 KiB page; ordinary plans add a few kilobytes. The page laws gain the plans.
- **The number** of `AGENT_DISMISS_PLAN` is the next free client message number when this change lands. Refreshed at implementation, flagged: 30 went to `agents-session-info`'s `AGENT_SET_TITLE`, 31 is `AGENT_LIST`, 32 to 63 are the core's, and the clients' second block has 64 (`AGENT_CHOOSE`) and 65 (`AGENT_FIND_FILES`), so it is 66 (decision 12). It joins `policy::AgentRequest` for the refusal below protocol 4.
- **`initialize`.** `clientCapabilities` is `{"auth":{"terminal":true}}` today; `plan: {}` is added beside it.
- **Drawing.** The plan block is part of the zone, drawn from the zone's token set in the profile's theme (`agents-zone-theme-scope`). Nothing in it moves: the in-progress mark is a still shape, so "Motion only while an agent works" is untouched. It sits between the conversation, whose last row is `agents-zone-attention`'s working row, and the prompt input.
- **The dump.** The `--- plan` lines follow the `--- agent` line, its `--- note` and `agents-commands`' lines; `--- working`, `--- spinner` and `--- motion` are unaffected.

### 12. Refreshed at implementation against main 6d41818 (2026-11-29), flagged

Main gained the review remediation (#152 to #159), `agents-event-bounds`, `agents-checkpoint-deltas`, `agents-absorb-cost`, `agents-zone-focus-and-scroll`, the prompt input's rows and footer (#160, #161, #162, #166), `agents-zone-review-fixes` (#168) and `agents-session-info` (#170) after this design was last refreshed (#145). Each item below changes what decisions 1 to 11 say, and is a decision of this design from now on.

- **Modules** (#157). `acp/reduce.rs` is `acp/reduce/`, so plans get `acp/reduce/plans.rs`, called from `reduce/mod.rs`'s `update` and `reduce/lifecycle.rs`'s `ready`. `acp/checkpoint.rs` is `acp/checkpoint/{mod, state, format, adopt}.rs`. `brindle-transcript`'s `lib.rs` holds only `Transcript`'s fields; the types are in `event.rs`, the fold in `fold.rs`, and replay and pages in `page.rs`. `src/agent/model.rs` is `src/agent/model/`, so the model's plan code is `model/plan.rs`, and the dump is `model/dump.rs`. Both new pure files join `PURE_MODULES` (`tests/architecture.rs`) and fcis's "Whole pure modules" table.
- **The dismissed records in the checkpoint** (`agents-checkpoint-deltas` decision 4, the known fix). `dismissed` can reach `PLANS_LIMIT`, so it is not small, bounded state: a segment writes it only when it differs from what the last record left, `[]` when it became empty, and leaves it out otherwise. `Written` keeps the last records' `dismissed` beside `methods`, and `WrittenChanges` carries it; a base writes it whole, left out when empty. Decoding takes the last `dismissed` written. The module doc's format table gains the row.
- **Bounds** (`agents-event-bounds`). One plan is one event, within `MAX_EVENT` (1 MiB less 1 KiB): `acp/limits.rs` gets `PLAN_EVENT`, the most one `Plan` encodes to (256 items of a 1 KiB text, each escaped, with their fields; or 64 KiB of Markdown and a `MAX_PATH` path, escaped; an id of `MAX_PLAN_ID` = 1 KiB, as a call id is), a row in its table, a `const` assertion, and a generator in its property test. I2's `LARGEST_CHECKPOINT` adds `PLANS_LIMIT`: the plans in the base's log and the dismissed records in its state are 4 MiB together, counted encoded. The 12.7 MiB that was to spare is 8.7 MiB.
- **Two counts in the form** (decisions 1 and 5). The block's dropped-items line and cut mark need the event to carry them: `PlanBody::Items` gains `omitted` (items past `MAX_PLAN_ITEMS`, left out when 0) and `PlanBody::Markdown` gains `cut` (its text was cut at `PLAN_TEXT`, left out when false). Items that couldn't be read are only in the notice.
- **The forms** (decision 2). `Update::Plan(PlanChange)`, with `PlanChange::Set { plan, unreadable }` (the plan as sent, not yet bounded or cleaned, and how many entries couldn't be read), `PlanChange::Removed { id }` and `PlanChange::Unreadable { what }` for a `plan_update` of another `type`, without a `plan`, or with an empty or missing `planId`, and a `plan_removed` with an empty one. `Dialect::session_update` already decodes every update, so no new dialect method is needed.
- **Notices** (decision 8). A plan's notice is written only when the plan kept changes (an agent resending a 300-item plan unchanged writes one notice, not one per update), and none during a muted load's replay: the replay's plans apply, its notices would be the earlier run's.
- **The message number** (decision 11) is 66. The answer is `OK` or `ERROR`; no server message is added. `WELCOME` gains no flag: a core from before this change never sends a plan, so its client has nothing to dismiss.
- **Clients** (`process R4`). A session has one attached client, and another that attaches takes it over (`an_attach_replays_the_agent_sessions_log_and_another_client_takes_it_over`), so "every attached client" is the one attached and any that attaches later, through its replay. Task 3.1 tests it so.
- **A new ACP session** (decision 11). `reduce/lifecycle.rs`'s `ready` already keeps the title, usage and details for the same ACP session (`agents-session-info` decision 3) and drops them for another; the plans and dismissed records follow the same rule there: a conversation opened by `session/new`, or a continue whose session isn't the log's conversation, removes every plan, a `PlanRemoved` each, and the dismissed records. A continue into a fresh log keeps what its load's replay brought.
- **When a dismissal is stored.** A dismissal is the user's, so it must survive a restart before anything else happens: the reducer marks a new `Moment::Dismissed`, which `policy::agent_checkpoint_due` checkpoints at. An agent's plan update marks no moment (decision 9's "a plan update lost in a restart" stands).
- **`initialize`** (decision 11). `clientCapabilities` is now `{"auth":{"terminal":true},"session":{"configOptions":{"boolean":{}}}}`, with `"terminal":true` after it when terminals are offered (`agents-client-terminals`); `"plan":{}` goes after `session`, before `terminal`. The pinned lines in `rpc.rs`, `reduce/lifecycle.rs` and `tests/agents.rs` change with it.
- **The client's fold** (`agents-absorb-cost`'s two-phase absorb). The reader thread folds events into `shared.rs`'s `Transcript`; a `Plan` or `PlanRemoved` sets the drained `Changes`' `plans_changed`, and the model copies `Transcript::plans` under the lock as it copies the commands and options, then builds the block's parts (the summaries and the items' rendered Markdown) outside it, at absorb, never in `render` (`process R14`).
- **Where the block sits** (decision 6). The queue row is inside the `PromptInput` now, with the attachments row, the completion list and the footer (#160 to #166, #170), so "above the queue row" is "above the prompt input": the block is the first thing under the conversation, above the alert, the login row and the prompt input, outside the scroller.
- **Pointer presses** (`agents-zone-focus-and-scroll` decision 1). The plan's trigger and dismiss mark take no focus, so the zone's press rule puts the caret in the prompt input after a press on them: typing goes on there. The agent-zones delta gains that scenario.
- **The dump** (decision 7). The list lines now end with `agents-session-info`'s `--- usage` and `--- session-info`, so the `--- plan` lines come after those and before the first `--- entry`. A Markdown plan's line adds `title="…"`, the summary its closed line shows, and both kinds add `omitted=N` or `cut=yes` when set.
- **Tool rows start closed** (#168) and `Shown` lives in `src/config.rs`; `plan_details` decodes into it beside `tool_details`, and starts closed as they do.
- **Captures** (task 1.1). Still none: no fixture in `remote-agent/tests/fixtures/acp/` and no `origin/capture/*` branch holds a `plan`, `plan_update` or `plan_removed` update (the `plan` strings there are Antigravity's and Claude's Plan mode and command). The mapping follows the schema crate's types (1.22.0), and the change's report carries a capture request; task 1.1 and 2.5 stay open for it. Settled by decision 13.

### 13. As built: the captures (task 1.1, 2026-11-29)

`scripts/capture-plan.py` ran each agent on Windows on a task of several steps and on one asked to keep a task list (`calc.py`'s `add` and `mul` to fix, then `python -m unittest`), with today's `initialize` and with `clientCapabilities.plan: {}` advertised. The nine redacted logs are `remote-agent/tests/fixtures/acp/<agent>-<version>-plan-{multistep,tasklist}[-advertised].log`, and `reduce`'s `every_plan_capture_holds_its_agents_plans_and_repeats_cost_nothing` replays each (task 2.5).

- **No agent sends a plan unprompted.** On the plain multi-step task none did; each that sends one did so only when asked to keep a task list.
- **Claude** (`claude-agent-acp` 0.113.0) sends `plan { entries }` with today's `initialize`. When the client advertises `clientCapabilities.plan`, it sends `plan_update` of `{type: "items", planId: "plan", entries}` instead, never both forms. Either way it is 20 updates for 4 items, each the whole list, and 8 of the 19 consecutive pairs are byte for byte the same. The reducer's rule that an update equal to the plan held sends nothing (decision 3) makes those repeats free: no event, no checkpoint, no log growth, and nothing for a client to absorb or draw. The replay counts 12 `Plan` events for the 20 updates.
- **Copilot** (1.0.117) sends `plan { entries }` whether or not the capability is advertised: 5 whole-list updates, none repeated.
- **Codex** (`codex-acp` 2.12.1) sends no plan.
- **Antigravity** (1.5.17) sends no ACP plan. It keeps its steps with a tool call of its own, `update_steps` (kind `other`, `rawInput.steps: [{status, title}]`), called 4 times in the capture, which stays a tool row. A possible follow-up is to show `update_steps` as a plan; it is not built here.
- **The fields.** Statuses are `pending`, `in_progress` and `completed`. Priority is always `medium`, so no captured item gets the high-priority mark. No entry's text holds Markdown, no update carries `_meta`, and no agent sent `plan_removed`. A finished plan is never withdrawn: each agent's last update has every item completed, which is what decision 4's "a plan stays until the agent replaces or removes it" and the dismissal are for.

## The user's decisions

The user settled each on 2026-11-25, one at a time: the plan shows above the prompt input, staying in view (decision 6). It starts closed, as one line with the count and the current step, and `[agent] plan_details` opens it by default (decisions 5 and 6). A plan stays until the agent replaces or removes it, which the user chose over clearing a finished one at the next turn, and the user can dismiss one, since agents often forget to check items off (decision 4). Only high-priority items are marked (decision 6). Brindle tells v1 agents it takes the newer form, so they may send named and Markdown plans and withdraw them (decision 2).

The bounds are 256 items a plan and 64 KiB of Markdown, and the number of plans isn't limited, which the user chose over a cap of 8; their size together is bounded instead (decision 3).

None is open.

## Risks / Trade-offs

- No capture shows what agents really send → the first task captures it, and the mapping follows ACP's types, which are small and fixed.
- A plan above the prompt input takes room from the conversation → one line when closed, at most 12 rem when open.
- A plan stays until someone removes it, so a stale one sits above the prompt → it is one line when closed, and Dismiss Agent Plan puts it away for good unless the agent changes it.
- A dismissed plan can't be brought back by hand → the agent's next change to it brings it back, and the tool rows record what was done.
- The agent isn't told of a dismissal → it is only about what Brindle shows; the agent's own view of its plan is unchanged.
- An agent that never marks its last step done leaves its plan on view → it is closed by default, and the agent's next plan replaces it.
- One open state for all of a session's plans → several plans at once are rare, and one action stays enough.

## Migration Plan

Nothing to migrate. A session checkpointed before the change has no plan until its agent next sends one.
