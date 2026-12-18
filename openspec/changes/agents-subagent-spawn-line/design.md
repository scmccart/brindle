# Design

## Context

See proposal.md for why. Written 2026-12-18 against `origin/main`, with `agents-air-background-work` archived (2026-12-14) and built. The user's decisions there are binding: a subagent's own line opens its conversation (2026-12-06), a link comes from structured data only and is never guessed (decision 4), one dropdown and Next Subagent reach every subagent (open questions 4 and 7), and a cancel with no turn sends nothing (open question 5). This change adds the line open question 7 deferred and removes none of them.

What the code does today:

- **The reducer** (`remote-agent/src/acp/reduce/children.rs`, `subagent_spawned`): a new child session gets the next `ThreadId`, a `Child` record (`Event::Child`, main transcript) and, when there is room, a `ThreadLog` whose first entry is the relayed prompt. A repeat announcement of a held child sets it `Running` again and returns. A spawn naming the conversation's own session or a muted replay's child is refused as unreadable. Past `MAX_CHILDREN` (64) a notice is said once and nothing is kept. `link` sets `Child.call` at the first child tool call whose `parentToolUseId` names a call the parent's log holds. `forget_children` (a rewind, a new conversation) drops every log and ends running children `Disconnected`, keeping the records; a clear (`Event::Cleared`) cuts records and entries alike.
- **Entries** are added to any thread's log by `Step::add_in(thread, entry)`, which ends the open text run. A main step's events and a thread's go out separately (`Output::threads`): within one step a thread's events go before its main events (`agents-air-background-work` decision 14).
- **The transcript** (`transcript/src/event.rs`): `Entry` is a closed, internally tagged enum (`"type"`), ten kinds from `user` to `compaction`. Its fixtures are `transcript/tests/fixtures/v4/added-*.json`. Every `match` on `Entry` names each kind (no `_ =>`), in about 40 files across the three crates.
- **The client** decides a tool line at render (`ChatModel::tool_line`, `src/agent/model/children.rs`): `tool::subagent_line` (`src/agent/tool.rs`) for a call a child is linked to, giving `SubagentLine { thread, status, description }`; `ToolLine::press` sends a subagent's line to `LinePress::Conversation(thread)`. Step runs (`src/agent/model/list/steps.rs`, `step_runs`) take each entry's `Role` (`Step { drawn, pending }`, `Cut`, `Skip`) from `blocks.rs`, and `Context::child_runs(id)` keeps a run live while the child linked to member `id` runs. A `Dropped` child chosen from the menu shows `LOG_DROPPED` and stays.
- **The captures** (`remote-agent/tests/fixtures/acp/`): B3 (`…-air-subagent.log`) sends the root's `agent_message_chunk`, then `subagent_spawned` (no tool call id), the child's traffic, `subagent_state_update`, then the root's `echo done` call. B5 (`…-air-subagent-parallel.log`) sends two `subagent_spawned` back to back, then the root's text. B6 (`…-air-forked-skill.log`) sends a typed `/tally` spawn whose child names `forked-command-tally`, then a Skill `tool_call`, a second `/tally` spawn, and that child's first `tool_call` naming the Skill call as `parentToolUseId`, so the link comes after the spawn. B7 (`…-air-subagent-load.log`) replays the user message, then `subagent_spawned` under `ROOT:replay-subagent:TOOLUSEID`, the child's history, the root's later calls, and the child's `completed` last. B11 (`codex-acp-2.14.0-air-subagent-codex.log`) sends `subagent_spawned {name: "List files", task: "Delegated task for List files"}` between the root's commands and its `wait` call. `the_subagent_captures_give_each_child_its_record_and_log` and `the_background_work_load_capture_replays` (`acp/reduce/mod.rs`) replay them.
- **The reference** (AI Elements Subagent, https://ui.shadcn.com/docs/ai-elements/radix/subagent, read 2026-12-18): a `Trace` whose `TraceCollapsibleTrigger` holds a `TraceLine` (`TraceIcon`, `TraceTitle` such as "Ran the research agent", an optional `TraceDescription`), `status="running"` while it works, `"error"` when it failed, none once done; its content nests the subagent's calls and result, and a details variant puts the task there.

## Goals / Non-Goals

**Goals:**
- Every subagent Brindle keeps has exactly one line in its parent's conversation from its announcement on: the linked call's line when one is linked, else a line Brindle adds at the spawn.
- The line is placed by the order the agent sent things in, never guessed.
- Each decision a pure function with unit tests (`fcis R1`–`R3`); the wire change pinned by fixtures and fuzzed (`process R6`).

**Non-Goals:**
- Linking more subagents to calls, or reading Claude's unreported Agent call out of `parentToolUseId`: the link rule stays decision 4's.
- Showing the subagent's task, prompt or calls on the line (decision 5; the conversation shows them).
- Prompting, cancelling or stopping a subagent from its line (AIR's children allow none of it).
- A keyboard stop on the line (decision 6).
- ACP v2's forms: `agents-acp-v2` maps them onto the same entry (decision 11).

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `Entry::Subagent { thread: ThreadId }`; its encoding, fold, page and fuzz case | pure, shared contract | `brindle-transcript` (`event.rs`, `fold.rs`, `page.rs`, `fuzz.rs`) |
| Adding the entry at a new child's announcement | pure (the reducer) | `brindle-remote-agent`, `acp/reduce/children.rs` |
| The entry's measure; the checkpoint's check of the thread it names | pure | `acp/limits.rs`, `acp/checkpoint/state.rs` |
| The start line (`spawn_line`), the shared state words, the line's press, its step role, the run kept live, the dump's line | pure, GPUI-free model | `brindle`: `src/agent/tool.rs`, `src/agent/model/children.rs`, `src/agent/model/list/{blocks,steps,mod}.rs`, `src/agent/model/dump.rs` |
| Drawing the line and taking its press | shell (view) | `src/agent/view.rs` (and its `view/` modules) composing `brindle-ui`'s Trace parts |

No crate reference changes (`ports R1`–`R3`); no platform code (`ports R4`, `R5`); no new message, so no envelope outside `src/server/client` (`types R9`). The reducer's addition is reducer code, which is pure; the view only draws what `spawn_line` says and routes the press `ToolLine::press`-style (`fcis R2`).

## Decisions

### 1. Build the line now

The condition `agents-air-background-work` open question 7 set ("if the dropdown proves too far") has not been tested in use, but the captures show the dropdown is the only way to a Claude or Codex subagent: no Agent call is ever reported on the root (B3, B5, B7), Codex links nothing (B11), and the one linked kind is a forked skill run through the Skill tool (B6). The user's 2026-12-06 decision ("the subagent's own tool line opens it") then holds for almost no subagent. *Recommended:* build it. *Alternative:* keep this change proposal-only until the dropdown is shown to be too far in use. Listed for the user (open decision 1).

### 2. A new entry kind, not a place on the record

The parent's log gains `Entry::Subagent { thread: ThreadId }`, encoded `{"type":"subagent","thread":N}`. It names the thread and nothing else: the name, task and state are the record's (`Child`), which changes whole at each `Event::Child`, so the line reads them at render as `subagent_line` does and the entry never needs revising.

Why an entry: the renderer, step groups, paging, trims, the checkpoint, rewinds and the dump all work by entries, so a spawn placed as one is placed, paged, trimmed, cut and printed by the code that does so for everything else, in every thread (a nested spawn's entry goes in the parent subagent's log).

*Rejected:* a place on the record (`Child.at: Option<EntryId>`, the parent's next entry id at the spawn), drawn by inserting a made-up block into the list. It needs no new entry kind, but the list would splice blocks that come from no entry, the step groups and the dump would need a second source, and a trim or a rewind would have to be checked against the place by hand. *Rejected:* a record field naming the thread in a `Notice`: a notice isn't a step and carries text, not a thread.

### 3. When the entry is added

In `subagent_spawned`, after the new record is set and only for a new record: `add_in(Thread::of(parent), Entry::Subagent { thread })`, whatever the log decision for the child itself. So:

- **A repeat announcement** (Claude runs a child again when a SendMessage resumes it) adds no second entry: one line per subagent, at its first start. *Alternative:* a line per announcement, so a resumed subagent shows where it resumed; rejected for now since the record, and so every line naming it, would show the same state.
- **Past `MAX_CHILDREN`**, a refused spawn, or **a muted replay's** spawn add nothing: no record is kept, and a muted replay's kept log already holds the live spawn's entry (decision 8).
- **A child kept with `log: Dropped`** (no room for its log) still gets its entry: it has a record, and the press says why it can't open (decision 6).
- **A parent whose log is gone** (a nested spawn under a `Dropped` subagent) gets none: its traffic is dropped, as decision 4 of `agents-air-background-work` drops all of it.
- Adding the entry ends the parent's open text run, as a tool call does, so a message streamed across a spawn continues in a new entry after the line (B3, B5's order).

The record's `Event::Child` and the entry's `Event::Added` are emitted in that order. For a nested spawn the entry is a thread event, which goes out before the step's main events, so a client can see the entry before the record: the line draws nothing until the record comes (decision 5's `Unknown`), and the record's `background_changed` redraws it.

### 4. A linked subagent keeps one line

The entry is added at the spawn, before any link can exist: B6's child names the Skill call only in an update after `subagent_spawned`. A link can't be known at the spawn without guessing (decision 4 of `agents-air-background-work`), and the transcript has no event that removes an entry. So the entry stays, and the client decides at render: while the child has a `call`, the entry draws nothing and its step `Role` is `Skip` (runs go on through it, as through a hidden notice), and the linked call's line is the subagent's line, as built. Between the spawn and the link both lines show, the call's as its own line; the subagent never has two subagent lines.

*Rejected:* holding the entry back until the child's first update that names no held call: the first update (a `config_option_update`, B3) names nothing either way, so this would guess from timing. *Rejected:* a new `Removed { id }` event: a second wire form, and a fold rule that every reader of entry ids (sheets, points, permissions) would have to follow.

### 5. The start line

Pure, `src/agent/tool.rs`:

```rust
pub enum SpawnLine {
    Shown { thread: ThreadId, name: SharedString, status: TraceStatus, description: Option<SharedString> },
    Linked,    // a call is linked: draw nothing, Role::Skip
    Unknown,   // no record names the thread (yet): draw nothing, Role::Skip
}
pub fn spawn_line(log: Option<ThreadId>, thread: ThreadId, children: &[Child]) -> SpawnLine
```

- **Status**: `Running` while the child is `Running` or `Blocked`; once `Ended`, `Error` for `Failed`, `Plain` for every other end. **Description**: `waiting for approval` while `Blocked`; `failed`, `cancelled`, `disconnected` or an `Other` end's name once ended that way; none while running or once completed. The state words are factored out of `subagent_line` into one `child_words(state)` both use, so the two lines can't drift; `subagent_line`'s own choices (the call's status deciding `completed` and `failed`) stay as they are.
- **Title**: the child's name (Claude's names read as titles: "List files in directory", "List txt files", B3 and B5; Codex's "List files", B11; a forked skill's "/tally", B6). The reference's titles are sentences ("Ran the research agent"); a name is the subagent's own words and no sentence is built around it.
- **No task on the line.** The reference puts the task in the collapsible content, which the user's 2026-12-06 decision replaced with the subagent's own conversation; that conversation opens with the relayed prompt when there is one. So Codex's placeholder task ("Delegated task for List files") is never drawn, without Brindle judging which tasks are placeholders. *Alternative:* the task as the line's description, cut to one line, Codex's placeholder shown as sent. Listed for the user (open decision 2), since the proposal said "the child's name and task".
- `log` is the list's own thread, as for `subagent_line`; a child whose `parent` isn't `log` is `Unknown` (a client never holds such an entry, but the check costs nothing).

`BlockBody` gains `Subagent { thread, name, status, description }`, built from `spawn_line` at render as tool lines are (`ChatModel::tool_line`), so a child's change redraws the line without touching the list.

### 6. The press

`LinePress::Conversation(thread)`, the press a linked subagent line already has: the model shows the child (sending `AGENT_WATCH`), and for a `Dropped` log shows `LOG_DROPPED` and stays, as choosing it from the menu does. The line has no sheet, so it isn't a stop of Previous and Next Tool Call, and like a step group's summary line it adds no keyboard stop: Next and Previous Subagent reach every subagent in spawn order already. A named element `subagent:ENTRY` (beside `tool:ENTRY`) lets the debug hooks press it.

### 7. Step groups

A shown start line is `Role::Step { drawn: true, pending: None }`, so it joins its turn's run like a tool call (B3: the line and `echo done` form one group; B5: the two lines form `Took 2 steps`). `Context::child_runs(id)` also answers true for a subagent entry whose child is live, so a group holding the line of a running subagent stays `Live` after its turn ends, as decision 6 of `agents-air-background-work` keeps a linked call's group live; Claude's background subagents (B4) thus hold their group open with a spinner until they end. A start line counts as one step and never as a failed one: the summary's failures stay its tool calls'.

*Alternative for the group:* the line as a step whose run goes `Done` at the turn's end like any other, the line's own spinner alone saying the subagent runs. Listed for the user (open decision 3), since a background subagent may keep a finished turn's group open for minutes.

*Rejected:* the line as a `Cut`, standing between groups: a turn that starts two subagents and runs a command would show three lone lines and break the "steps of a turn" reading the reference's Chain of Thought gives.

### 8. Replays

- **A muted replay** (a continue into a kept log) adds no record (decision 14 of `agents-air-background-work`) and so no entry; the kept log's live entry names the live child's thread, whose record the checkpoint kept. Nothing needs to find "the live child it was": the line names a `ThreadId`, never an ACP session id, and a replayed child's made-up id `ROOT:replay-subagent:TOOLUSEID` never reaches the line.
- **A shown replay** (a fresh log) adds the record and the entry where the spawn comes (B7: after the replayed user message, before the root's later calls); the child stays `Running` until its `subagent_state_update` at the replay's end, so its line and its group spin until then, as the record already does in the menu.

### 9. Trims, rewinds, clears, bounds

- **A trim** of the parent's log may drop the entry; the subagent is still in the menu and Next Subagent. A subagent's own log trims its nested spawns' entries the same way.
- **A rewind** cuts the entries from its point on, start lines included; `forget_children` already drops every log and keeps the records, so an earlier start line presses into `LOG_DROPPED`.
- **A clear** cuts the entries and the records together.
- **Bounds** (`acp/limits.rs`): the entry's measure is a constant (its type and a `u32`), well under `ENTRY_LIMIT` and `MAX_EVENT`; a limits row pins it. At most `MAX_CHILDREN` entries exist per session, one per record. Nothing is added beside the log, so `LARGEST_CHECKPOINT` doesn't move: entries count within `LOG_LIMIT` and `CHILD_LOG_LIMIT`, and the limits test that pins its figure is the check.

### 10. Wire and state (`process R4`–`R6`, `R15`; `R1`–`R3`, `R12`)

Client protocol 4 and its transcript are unreleased (`v0.3.0` predates them), and the user treats them as amendable in place: the entry kind joins protocol 4 with no new version and no `Welcome` flag, and nothing is marked as a migration.

- **Versions that meet**: a core and a Brindle of this change read it. A protocol 4 client of an older dev build can't decode `"type":"subagent"` and says it can no longer show the session until it is updated: the accepted risk `agents-clear-rename` decision 2 and `agents-air-background-work` decision 14 took for their kinds.
- **Pinned**: a fixture `added-subagent.json` (`{"entry":{"thread":1,"type":"subagent"},"event":"added","id":4}`), the fold and page tests, a fuzz case in `fuzz.rs`, and the core's transcript tests replaying B3, B5, B6, B7 and B11 with the entries in place. Existing fixtures stay byte for byte.
- **The checkpoint** writes the entry inside the log it belongs to, as any entry. Its decoder refuses a subagent entry naming a thread at or above the checkpoint's next thread id, as it refuses a thread not below the next (`refuses what this core wouldn't write`).
- **A core restart** restores the entry with its log; **a Brindle crash** reattaches and the main page carries it with the records; **an upgrade** moves the log as today. The holder sees opaque bytes (`process R1`).

### 11. ACP v2 (`agents-acp-v2`)

v2's `subagent_update` announces a child too. That change adds the same entry the first time it keeps a v2 child's record, by the same call in `children.rs`; nothing here is gated on the version: the entry is the transcript's, and each ACP version's implementation reaches it through the same reducer call, with no version check beside it.

### 12. The dump

Each subagent entry prints as one entry line `subagent thread=N name="NAME" state=STATE[ linked]`, `STATE` in the `--- child` line's words (`running`, `blocked`, `completed`, `failed`, `cancelled`, `disconnected`, `other:NAME`), so the e2e cases read the line and its state without a pointer. `docs/reference/debug-hooks.md` documents it and the `subagent:ENTRY` element.

## Design system

Reference URLs are at the pinned commit (`ui/README.md`, "Reference").

| Part | Follows | Difference | Kind |
| --- | --- | --- | --- |
| A subagent's start line | Subagent (https://ui.shadcn.com/docs/ai-elements/radix/subagent): a `TraceLine` with `TraceIcon` lucide `bot`, `TraceTitle` the subagent's name, `TraceDescription` its state's word, `status="running"` while it runs or waits and `"error"` when it failed | a press shows the subagent's conversation where the reference opens a `TraceCollapsibleContent` with its calls; no task in the line | approved: the user's decision of 2026-12-06 ("A child replaces the conversation"), the same difference `agents-air-background-work` approved for a linked call's line (its open question 1) |
| The line in a step group | Chain of Thought, as `agents-tool-steps` draws steps (https://ui.shadcn.com/docs/ai-elements/radix/chain-of-thought) | — | follows (unchanged parts) |

No gap: the line composes the Trace parts `brindle-ui` already has for tool lines and adds no variant. No Brindle addition.

## Risks / Trade-offs

- [A background subagent keeps a finished turn's group open with a spinner for as long as it runs] → the same as a linked call's group today; open decision 3 offers the alternative.
- [Between a forked skill's spawn and its link, the Skill call and the start line both show] → the Skill call's line is its own tool line until linked, so no subagent has two subagent lines; the link comes with the child's first or second update (B3, B6).
- [A streamed message is split at the spawn] → the spawn is where the agent put it; a tool call splits messages the same way.
- [A protocol 4 client of an older dev build can't read the new entry] → the accepted risk of unreleased protocol 4 (decision 10).
- [A resumed subagent's line stays at its first start] → its state shows on the line and in the menu; a line per announcement is decision 3's alternative.

## Migration Plan

1. The open decisions are answered or confirmed (tasks.md group 0).
2. Groups 1 to 5 of tasks.md build in order; nothing is persisted outside the unreleased protocol and checkpoint, so a rollback is a revert.

## Open decisions for the user

Each is decided as recommended in this design until the user answers.

1. **Build the line now** (decision 1). *Recommended:* build it: the captures show the dropdown and Next Subagent are the only way to nearly every Claude and Codex subagent. *Alternative:* keep this change proposal-only until the dropdown proves too far in use, the condition `agents-air-background-work` open question 7 set.
2. **The line shows the name only, not the task** (decision 5). *Recommended:* title the subagent's name, description its state's word, no task: the reference puts the task in the content the user's decision replaced with the conversation, and Codex's placeholder task is then never drawn without Brindle judging it. *Alternative:* the task cut to one line as the description, Codex's placeholder shown as sent.
3. **A group holding a running subagent's line stays live** (decision 7). *Recommended:* yes, as a linked call's group already does (`agents-air-background-work` decision 6), so the two kinds of subagent line behave alike. *Alternative:* the group ends with its turn, and the line's own spinner alone says the subagent runs.
4. **One line per subagent, at its first start** (decision 3). *Recommended:* one line; a resume (SendMessage) adds none. *Alternative:* a line at each announcement.
