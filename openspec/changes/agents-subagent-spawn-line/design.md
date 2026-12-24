# Design

## Context

See proposal.md for why. Written 2026-12-18 against `origin/main`, with `agents-air-background-work` archived (2026-12-14) and built, and revised the same day with the user's answers (section "Decided by the user") and again with the SendMessage capture (decisions 3a and 3b). Refreshed 2026-12-24 against the code it is built on, after `agents-breadcrumb-menus` (archived 2026-12-23), and with task 2.1 landed. The user's decisions there are binding: a subagent's own line opens its conversation (2026-12-06), a link comes from structured data only and is never guessed (decision 4), one menu (the conversation menu now) and Next Subagent reach every subagent (open questions 4 and 7), and a cancel with no turn sends nothing (open question 5). This change adds the line open question 7 deferred and removes none of them.

What the code does today:

- **The reducer** (`remote-agent/src/acp/reduce/children.rs`, `subagent_spawned`): a new child session gets the next `ThreadId`, a `Child` record (`Event::Child`, main transcript) and a `ThreadLog` whose first entry is the relayed prompt. The log is always there: at most `MAX_FULL_LOGS` (4) are full and the rest short (`LogSize`), each trimmed and its newest entry cut to its bound, none dropped (`agents-breadcrumb-menus` decision 5). An announcement of a held child, under its id or a generation of it (`BASE:generation:N`; decision 3a, task 2.1, landed), keeps its first name, takes the new task, runs it again (blocked while a request of its own waits), and returns. A spawn naming the conversation's own session or a muted replay's child is refused as unreadable. Past `MAX_CHILDREN` (64) a notice is said once and nothing is kept. `link` sets `Child.call` at the first child tool call whose `parentToolUseId` names a call the parent's log holds. `forget_children` (a rewind, another conversation) ends running children `Disconnected` and forgets the agent's ids; a child whose record the main log keeps stays held in `Children::past` with its log, to be read. A clear (`Event::Cleared`) cuts records, logs, and entries alike. `Child.task` is a `String`, cleaned and cut at `MAX_CHILD_TASK` by `child_field`, empty when the agent sent none.
- **Entries** are added to any thread's log by `Step::add_in(thread, entry)`, which ends the open text run. A main step's events and a thread's go out separately (`Output::threads`): within one step a thread's events go before its main events (`agents-air-background-work` decision 14).
- **The transcript** (`transcript/src/event.rs`): `Entry` is a closed, internally tagged enum (`"type"`), eleven kinds from `user` to `sent` (files the agent sent, `Entry::Sent`, so nothing here is called `sent`). Its fixtures are `transcript/tests/fixtures/v4/added-*.json`. Every `match` on `Entry` names each kind (no `_ =>`), in about 40 files across the three crates; `Entry::cut_to` (`transcript/src/cut.rs`) says what each kind keeps when it is cut to a bound.
- **The client** decides a tool line at render (`ChatModel::tool_line`, `src/agent/model/children.rs`): `tool::subagent_line` (`src/agent/tool.rs`) for a call a child is linked to, giving `SubagentLine { thread, status, description }`; `ToolLine::press` sends a subagent's line to `LinePress::Conversation(thread)`. Step runs (`src/agent/model/list/steps.rs`, `step_runs`) take each entry's `Role` (`Step { drawn, pending }`, `Cut`, `Skip`) from `blocks.rs`, and `Context::child_runs(id)` keeps a run live while the child linked to member `id` runs. Any child with a record can be shown (`can_show`); the breadcrumb's conversation menu lists them all, and a subagent's pending request is drawn at the main conversation's end too (`agents-breadcrumb-menus` decision 4).
- **The captures** (`remote-agent/tests/fixtures/acp/`): B3 (`…-air-subagent.log`) sends its Remote Control greeting before the prompt, then `subagent_spawned` right after it (no tool call id), the child's traffic, `subagent_state_update`, then the root's `echo done` call. B5 (`…-air-subagent-parallel.log`) sends two `subagent_spawned` back to back, then the root's text. B6 (`…-air-forked-skill.log`) sends a typed `/tally` spawn whose child names `forked-command-tally`, then a Skill `tool_call`, a second `/tally` spawn, and that child's first `tool_call` naming the Skill call as `parentToolUseId`, so the link comes after the spawn. B7 (`…-air-subagent-load.log`) replays the user message, then `subagent_spawned` under `ROOT:replay-subagent:TOOLUSEID`, the child's history, the root's later calls, and the child's `completed` last. B11 (`codex-acp-2.14.0-air-subagent-codex.log`) sends `subagent_spawned {name: "List files", task: "Delegated task for List files"}` between the root's commands and its `wait` call. `the_subagent_captures_give_each_child_its_record_and_log` and `the_background_work_load_capture_replays` (`acp/reduce/mod.rs`) replay the captures.
- **The SendMessage capture** (task 0.1, done: `claude-agent-acp` 0.117.1, sanitized, branch `capture/spawn-line-sendmessage` commit `b4084282`, `docs/research/spawn-line-sendmessage/claude-agent-acp-0.117.1-air-subagent-sendmessage.log`; read line by line 2026-12-18). The prompt starts a subagent, then resumes it with SendMessage:
  - `subagent_spawned {subagentSessionId: "a08e…", name: "lister", task, prompt}` (line 12); the child's updates on `a08e…`; `subagent_state_update a08e… completed` (23) **before** the SendMessage call.
  - The root then reports SendMessage as an ordinary `tool_call` (25: `_meta.claudeCode.toolName` `"SendMessage"`, kind `other`, no `parentToolUseId`), its `rawInput` on the update (26: `{to: "lister", message, summary, type: "message", recipient: "lister", recipient_kind: "name", content}`), which carries no `_meta`. Both come before the generation's spawn (28), and `rawInput.message` is byte for byte the generation's `task` and `prompt` (checked 2026-12-18); `content` is a cut copy of it.
  - The resume is **not a repeat of the same id**: `subagent_spawned {subagentSessionId: "a08e…:generation:2", name: "List files in directory", task, prompt}` (28), `task` and `prompt` both the SendMessage text, and the name **different** from the first (`lister` was the Agent call's name; the generation's reads as its description, as B3's first spawn's name did).
  - Generation 2's traffic is split: its three `config_option_update`s go to session `a08e…:generation:2` (29, 35, 37), and the one at 35 carries `parentToolUseId` naming the **original** Agent call; its answer, an `agent_message_chunk`, goes to the **base** id `a08e…` (38), with no `parentToolUseId`. It sends no tool call.
  - SendMessage completes (30: `"Resuming agent lister"`, `resumedAgentId` the base id), a ListAgents `tool_call` follows (32–34), then `subagent_state_update a08e…:generation:2 completed` (39). No state update ever says `running`; each id gets exactly one `completed`.
  - After the turn's end, `async_task_spawned` `autonomous-turn-…` (66: `taskType: "turn"`, `showInTranscript: false`) runs a second root turn that reports the hand-back.
  - No `session/load` of this conversation was captured: what a load replays of a resume is still unknown (task 5.1).
- **The reference** (AI Elements Subagent, https://ui.shadcn.com/docs/ai-elements/radix/subagent, read 2026-12-18): a `Trace` whose `TraceCollapsibleTrigger` holds a `TraceLine` (`TraceIcon`, `TraceTitle` such as "Ran the research agent", an optional `TraceDescription`), `status="running"` while it works, `"error"` when it failed, none once done; its content nests the subagent's calls and result, and a details variant puts the task there.

## Goals / Non-Goals

**Goals:**
- Every subagent Brindle keeps has exactly one live line in its parent's conversation from its announcement on: the linked call's line when one is linked, else the line Brindle adds at the spawn.
- Each resume leaves an inert line where it happened, so the parent's conversation reads in the order the agent worked; when the resume matches the SendMessage call that sent it, that call's row is the line (decision 6a), so the message shows once.
- Lines are placed by the order the agent sent things in, never guessed; the task is shown as the agent sent it, never supplied or filtered by Brindle.
- Each decision a pure function with unit tests (`fcis R1`–`R3`); the wire change pinned by fixtures and fuzzed (`process R6`).

**Non-Goals:**
- Linking more subagents to calls, or reading Claude's unreported Agent call out of `parentToolUseId`: the subagent-to-call link stays decision 4's. The one widening is a resume's message entry naming its SendMessage call (decision 6a), by the user's decision.
- Showing the subagent's prompt or calls on the line (the conversation shows them).
- Prompting, cancelling or stopping a subagent from its line (AIR's children allow none of it).
- A keyboard stop on either line (decision 7).
- ACP v2's forms: `agents-acp-v2` maps them onto the same entries (decision 12).

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `Entry::Subagent { thread }` and `Entry::SubagentMessage { thread, name, task, call }`; their encoding, cut, fold, page, and fuzz cases | pure, shared contract | `brindle-transcript` (`event.rs`, `cut.rs`, `fold.rs`, `page.rs`, `fuzz.rs`) |
| `generation_base(id)`, the parse of a resume's id; `Children::thread` resolving a generation id to its held base | pure | `brindle-remote-agent`, `acp/reduce/children.rs` |
| Reading SendMessage's `_meta.claudeCode.toolName` and `rawInput` `to`, `recipient` and `message` into `ToolDetail` | pure decode, version module | `acp/air.rs` helpers beside `parent_tool_use`, called from `acp/v1/decode.rs`; fields in `acp/forms.rs` |
| The turn's SendMessage calls (`MessageCalls`) and `message_call`, the match of a resume to one | pure | a new `acp/reduce/messages.rs` (in `PURE_MODULES` and `fcis`'s table) |
| Adding the entries at a new child's announcement and at a resume | pure (the reducer) | `brindle-remote-agent`, `acp/reduce/children.rs` |
| The entries' measures; the checkpoint's check of the thread each names | pure | `acp/limits.rs`, `acp/checkpoint/state.rs` |
| The live line (`spawn_line`), the Messaged line (`message_line`), the shared state words, the one-line task, the press, the step roles, the run kept live, the dump's lines | pure, GPUI-free model | `brindle`: `src/agent/tool.rs`, `src/agent/model/children.rs`, `src/agent/model/list/{blocks,steps,mod}.rs`, `src/agent/model/dump.rs` |
| Drawing the lines and taking their press | shell (view) | `src/agent/view.rs` (and its `view/` modules) composing `brindle-ui`'s Trace parts |

No crate reference changes (`ports R1`–`R3`); no platform code (`ports R4`, `R5`); no new message, so no envelope outside `src/server/client` (`types R9`). The reducer's additions are reducer code, which is pure; the view only draws what `spawn_line` and `message_line` say and routes the press `ToolLine::press`-style (`fcis R2`).

## Decisions

### 1. Build the line now (decided by the user, 2026-12-18)

The condition `agents-air-background-work` open question 7 set ("if the dropdown proves too far") has not been tested in use, but the captures show the dropdown (the conversation menu now) is the only way to a Claude or Codex subagent: no Agent call is ever reported on the root (B3, B5, B7), Codex links nothing (B11), and the one linked kind is a forked skill run through the Skill tool (B6). The user's 2026-12-06 decision ("the subagent's own tool line opens it") then holds for almost no subagent. The user confirmed building it now.

### 2. Two new entry kinds, not a place on the record

- **The spawn:** `Entry::Subagent { thread: ThreadId }`, encoded `{"type":"subagent","thread":N}`. It names the thread and nothing else: the name, task and state are the record's (`Child`), which changes whole at each `Event::Child`, so the live line reads them at render as `subagent_line` does and the entry never needs revising.
- **A resume:** `Entry::SubagentMessage { thread: ThreadId, name: String, task: Option<String>, call: Option<EntryId> }`, encoded `{"name":"…","thread":N,"type":"subagent_message"}`, with `"task":"…"` and `"call":ID` each added when present. The name and task are the ones that resume sent, fixed at the entry's `Added` (cleaned and cut at `MAX_CHILD_NAME` and `MAX_CHILD_TASK` by `child_field`, as the record's), the task left out when the agent sent none or an empty one. `call` is the SendMessage call in the parent's log that sent this resume (decision 6a), fixed at `Added` too, since the match is made before the entry is added; left out when none matched. The line is inert, so what it says can't come from the record, which the next resume overwrites; and the record keeps its first name (decision 3b), so the resume's name is the entry's alone.
- *Why two kinds and not one with a `kind` field:* a spawn entry carrying a task would be a state the live line ignores, and a message entry without its own task would show the record's latest one. Two kinds rule both out, and every `match` names each.

Why entries: the renderer, step groups, paging, trims, the checkpoint, rewinds and the dump all work by entries, so a spawn or a resume placed as one is placed, paged, trimmed, cut and printed by the code that does so for everything else, in every thread (a nested spawn's entries go in the parent subagent's log).

*Rejected:* a place on the record (`Child.at: Option<EntryId>`), drawn by inserting a made-up block into the list: the list would splice blocks that come from no entry, the step groups and the dump would need a second source, a trim or a rewind would have to be checked against the place by hand, and a resume has no record of its own to carry a place. *Rejected:* a record field naming the thread in a `Notice`: a notice isn't a step and carries text, not a thread.

### 3. When the entries are added

In `subagent_spawned`:

- **A new record:** after the record is set, `add_in(Thread::of(parent), Entry::Subagent { thread })`, whether the child's own log is full or short.
- **A resume** (an announcement whose id resolves to a held child, decision 3a): after the record takes the task, keeps its name and runs again (decision 3b), `add_in(Thread::of(parent), Entry::SubagentMessage { thread, name, task, call })`, `parent` being the record's own, whichever session announced the resume, so the line is always in the list that knows the child; the name and task being the form's, the task `None` when absent or empty, and `call` decision 6a's match for a generation id (`None` for a repeat of the held id, which no capture shows SendMessage sending). The live line updates again through the record (decision 4).
- **A generation id whose base isn't held** adds nothing (decision 3a).
- **Past `MAX_CHILDREN`**, a refused spawn, or **a muted replay's** spawn add nothing: no record is kept, and a muted replay's kept log already holds the live entries (decision 9).
- Adding an entry ends the parent's open text run, as a tool call does, so a message streamed across a spawn or a resume continues in a new entry after the line.
- A resume also ends the subagent's own open text run. The capture showed that its answer (line 38) otherwise goes on the message it ended on before (line 22), as one text with no break; what it says after a resume answers the new message, so it is an entry of its own.
- **Bounded:** a session holds at most `MAX_CHILDREN` spawn entries. Message entries aren't counted apart: they are log entries like any, under `LOG_LIMIT` and `CHILD_LOG_LIMIT` (`SHORT_LOG_LIMIT` in a short one), trimmed with the log; an agent resuming a subagent thousands of times fills the log as thousands of tool calls would.

The record's `Event::Child` and the entry's `Event::Added` are emitted in that order. For a nested spawn the entry is a thread event, which goes out before the step's main events, so a client can see the entry before the record: the line draws nothing until the record comes (decision 5's `Unknown`), and the record's `background_changed` redraws it.

Task 0.1's capture (Context) settles the trigger: Claude's resume is a `subagent_spawned` under `BASE:generation:N`, which decision 3a resolves to the held child. In the capture's order the Messaged entry lands after the root's SendMessage `tool_call` and its `rawInput` update, and before the ListAgents call; it names the SendMessage call (decision 6a), so the Messaged line draws in the call's row and the entry itself draws nothing.

### 3a. A generation id resumes its base (fixes shipped behaviour; landed first, task 2.1)

**The bug**, as the reducer of `agents-air-background-work` shipped it: it looked every child id up exactly, so the capture's `a08e…:generation:2` is a new child: a second record (thread 2, named `List files in directory`, `Running`) with a log holding only its relayed prompt, since generation 2's `config_option_update`s are ignored as session state and its answer goes to the base id. That answer lands in thread 1's log while thread 1's record stays `completed`, so the subagent the person knows never runs again, and the menu shows a second subagent that did nothing. Each resume also spends a thread, a log slot and one of `MAX_CHILDREN`.

**The fix.** One pure function in `children.rs`, with unit tests:

```rust
/// `BASE` of `BASE:generation:N`, N a positive decimal integer with no sign
/// or leading zero, BASE not empty; None for any other id.
pub(super) fn generation_base(id: &str) -> Option<&str>
```

It splits at the last `:generation:` and parses nothing else: no other suffix, separator or case is read as a generation (`a1:generation:0`, `a1:generation:`, `a1:Generation:2` and `a1:generation:2x` are ordinary ids). `Children::thread(id)` answers the exact id's thread, else, when `generation_base(id)` names a held session, that session's thread; nothing is inserted for a generation id, so it costs no thread, log or `MAX_CHILDREN` place. Because `child_of`, `owns`, `subagent_state` and the permission route all go through `Children::thread`, generation 2's `config_option_update`s (ignored as a child's session state, as today), any permission request on it, and its `subagent_state_update` all reach the base's thread: the generation's `completed` ends the base's run (capture line 39). The muted set is checked the same way, so a muted replay's generation is counted with the replay. `subagent_spawned` then finds the generation's id held and takes the resume path (decision 3).

- **A generation id whose base isn't held** (never announced, past `MAX_CHILDREN`, forgotten by a rewind or a new conversation, whose kept logs no id names any more, or refused) is an unannounced session: its `subagent_spawned` keeps nothing and says nothing (past `MAX_CHILDREN` the notice was already said once), and its traffic is dropped as any unannounced session's. When its base is in a muted replay's set it is counted with the replay. It is never kept as a new child: a generation is the base's own continuation, and keeping it alone would rebuild the bug.
- **No guessing beyond the form:** only the exact `BASE:generation:N` shape the adapter defines is parsed, and only against a held id. The link rule is untouched: generation 2's `parentToolUseId` names the original Agent call, which the root never reported, so it links nothing, as before.

### 3b. The resumed record keeps its first name (decided here, by the user's rule)

The capture's generation names itself `List files in directory` where the first spawn said `lister`. The user's rule is "show what the agent sends, never supply a value". Both names were sent, so the design shows each where it was sent: the record keeps the first spawn's name (the subagent's identity, which SendMessage's `to` and ListAgents name too), so the live line, the menu, Next Subagent and the dump's child lines keep reading `lister`; the Messaged entry carries the generation's own name and task, so the resume's line reads `Messaged List files in directory` with the SendMessage text beneath. The record still takes the new task, so the live line shows the latest one; a resume that sends no task (an empty one) blanks the record's task, as the shipped repeat path does (decided by the user, 2026-12-18: "Blank it"), so the live line shows what the agent sent last, never an earlier task it didn't repeat. *Rejected:* keeping the earlier task over an empty one, which would show a value the latest message didn't send; the record taking the generation's name (the shipped repeat path's choice), which renames the subagent at each resume; and the Messaged line using the record's name, which would drop a value the agent sent.

### 4. A linked subagent keeps one live line

The spawn entry is added at the spawn, before any link can exist: B6's child names the Skill call only in an update after `subagent_spawned`. A link can't be known at the spawn without guessing (decision 4 of `agents-air-background-work`), and the transcript has no event that removes an entry. So the entry stays, and the client decides at render: while the child has a `call`, the spawn entry draws nothing and its step `Role` is `Skip` (runs go on through it, as through a hidden notice), and the linked call's line is the subagent's live line, as built. Between the spawn and the link both lines show, the call's as its own line; the subagent never has two live lines.

A message entry is drawn whether or not the subagent is linked: it marks a resume, which neither the linked call nor the live line shows.

*Rejected:* holding the entry back until the child's first update that names no held call: the first update (a `config_option_update`, B3) names nothing either way, so this would guess from timing. *Rejected:* a new `Removed { id }` event: a second wire form, and a fold rule that every reader of entry ids (sheets, points, permissions) would have to follow.

### 5. The live line (decided by the user, 2026-12-18: name and task)

Pure, `src/agent/tool.rs`:

```rust
pub enum SpawnLine {
    Shown { thread: ThreadId, name: SharedString, task: Option<SharedString>, status: TraceStatus, description: Option<SharedString> },
    Linked,    // a call is linked: draw nothing, Role::Skip
    Unknown,   // no record names the thread (yet): draw nothing, Role::Skip
}
pub fn spawn_line(log: Option<ThreadId>, thread: ThreadId, children: &[Child]) -> SpawnLine
pub fn task_line(task: &str) -> Option<SharedString>
```

- **Status**: `Running` while the child is `Running` or `Blocked`; once `Ended`, `Error` for `Failed`, `Plain` for every other end. **Description** (beside the title): `running` while `Running` (decided by the user, 2026-12-24, replacing "none while running"), `waiting for approval` while `Blocked`; `failed`, `cancelled`, `disconnected` or an `Other` end's name once ended that way; none once completed. While the session can't report (lost, broken, ended: `Context::reports`, review S5) a record that still reads running draws plain with no word, as its group reads over; `spawn_line` and `subagent_line` take `reports` and the life events redraw the lines. The state words are factored out of `subagent_line` into one `child_words(state)` both use, so the two lines can't drift; `subagent_line`'s own choices (the call's status deciding `completed` and `failed`) stay as they are.
- **Title**: the child's name (Claude's names read as titles: "List files in directory", "List txt files", B3 and B5; Codex's "List files", B11; a forked skill's "/tally", B6). A name is the subagent's own words and no sentence is built around it. A resume doesn't change it (decision 3b).
- **Task** (the user's answer): the record's task, beneath the title, exactly as the agent sent it, Codex's placeholder ("Delegated task for List files") included. `task_line` keeps the text up to its first line break (the line is one line) and returns `None` for an empty task, so no task draws no second line; the view cuts what doesn't fit the width with an ellipsis, as a tool line's title is cut. Brindle never supplies a task and never judges one a placeholder. A resume's new task replaces the shown one, since the record takes it.
- `log` is the list's own thread, as for `subagent_line`; a child whose `parent` isn't `log` is `Unknown`.

`BlockBody` gains `Subagent { thread, name, task, status, description }`, built in the model from `spawn_line` (`ChatList::line_draw`), not at render: whether a line draws at all decides the list's items and the step roles, so a record's arrival, link or change of state redraws it through `ChatList::background_moved`, which rechecks only the entries `Facts::lines` names (never a scan of the log). The Messaged row of a call (decision 6a) is decided at render, as tool lines are (`ChatModel::tool_line`), and spliced when it flips (`messaged_drawn`).

### 6. The Messaged line (decided by the user, 2026-12-18)

Pure, `src/agent/tool.rs`:

```rust
pub enum MessageLine {
    Shown { thread: ThreadId, name: SharedString, task: Option<SharedString> },
    Unknown,   // no record names the thread (yet): draw nothing, Role::Skip
}
pub fn message_line(log: Option<ThreadId>, thread: ThreadId, name: &str, task: Option<&str>, children: &[Child]) -> MessageLine
```

- **Title** `Messaged NAME` (lucide `bot`, as the live line), `NAME` the entry's own name, the one the resume sent (decision 3b); **task** the entry's own, through `task_line`. The record is read only to check the thread is a child of `log` (else `Unknown`). No status, no description, no spinner: the line says a message was sent, and the subagent's state is the live line's and the menu's.
- `BlockBody` gains `SubagentMessage { thread, name, task }`.
- Where it draws: at the entry's own place when its `call` is `None`, names a call the list doesn't hold (trimmed, or in an older page not fetched yet, whose fetch then moves the line to the call's row), or names a call that failed (which then shows its own tool line and its failure); else the entry is `Role::Skip` and the line draws in its call's row (decision 6a).

### 6a. The Messaged line replaces its SendMessage row (decided by the user, 2026-12-18)

The root reports SendMessage as an ordinary call just before the generation's spawn (capture lines 25, 26, 28), so without a link the conversation says the same thing twice. The user decided the Messaged line replaces the SendMessage row when one is present, and that several messages to one subagent are handled: each call that sent a resume becomes that resume's Messaged line.

**Reading the call** (`acp/v1/decode.rs`, through helpers in `acp/air.rs` beside `parent_tool_use`, so no field name leaves the version module, `ports R14`). Two new `ToolDetail` fields: `sends_message: bool`, true when the update's `_meta.claudeCode.toolName` is exactly `"SendMessage"` (an unread or other name is false, as `backgrounded`); and `message: Said<MessageForm { to: String, text: String }>` from the update's `rawInput`, `Said` being the forms' own three states: `Nothing` while there is no input (absent, `null`, or an empty object), `Is` when it reads, `Unreadable` for any other. `to` is `rawInput.to`, else `rawInput.recipient`; both present and different, either not a non-empty string within `MAX_CHILD_NAME` with no control character, or `message` not a string, is `Unreadable`. The text is kept a little past `MAX_CHILD_TASK`, as the other raw input fields are, and the reducer cleans and cuts it with `child_field`, as a resume's task is. The tool name comes on the `tool_call`, the input on a later update (capture 25, 26), so they are separate fields that the reducer joins by call id. Every call's `rawInput` is read, since an update doesn't name its tool; only a held call's is kept.

**The turn's calls** (`Children.messages: MessageCalls`, a queue of `MessageCall { call: EntryId, said: Said<MessageForm> }`, oldest first, in `acp/reduce/messages.rs`). A root-session call enters at the `tool_call` that opens it, when its detail says `sends_message` and its status isn't `failed`; no later message of the call can bring it in or back, so a matched call's own `completed` doesn't. A later update with an input replaces its `said`. A call whose status becomes `failed` leaves (it sent nothing; a retry with the same text must not link to it), as does one trimmed from the log. The queue is emptied when a turn starts or ends, the agent's own included, at each user message of a shown replay (its turns' starts), at a replay's end, when the agent stops, and by a rewind, a clear, and `forget_children`; it holds at most `MAX_MESSAGE_CALLS` (64) calls, oldest out first. Calls in a subagent's log never enter it. It is not checkpointed, and always compares equal, as the reducer's other memory-only state (`DiffMemo`, `StandardSeen`): a core restart between a call and its resume loses only the link, and both then show.

**The match** (pure, `messages.rs`, unit tests):

```rust
/// The call of `calls` that sent a resume of the subagent named `name`
/// with task `task` (both as kept): the oldest whose input came naming
/// `name` with the text `task`; None for an empty task, while a call of
/// `calls` still lacks its input, or when `holders` (held subagents named
/// `name`) isn't 1.
pub(super) fn message_call(calls: &MessageCalls, name: &str, task: &str, holders: usize) -> Option<EntryId>
```

At a generation id's `subagent_spawned` sent on the conversation, for a held base B whose parent is the conversation (decision 3a), the reducer calls it with B's record name, the form's task as kept, and the number of records with that name (those a rewind left behind included: the safe side); a match leaves the queue and goes in the entry's `call`.

- **The key is exact structured data**: the tool name from `_meta.claudeCode`, the recipient equal to the base's first name (decision 3b keeps it; the capture's `to` is `lister`, the generation's own name `List files in directory` is never compared), and the message text equal to the generation's task (capture 26 and 28), both as kept: two long messages alike in their first `MAX_CHILD_TASK` bytes pair as identical ones do, and their lines read the same.
- **Several messages to one subagent**: each generation takes the oldest call whose recipient and text match, so two different messages each find their own call, and identical ones pair first in, first out: Claude resumes a subagent's generations one after another, in the order the calls were sent. Each linked call's row is its own Messaged line, at its own place; the live line keeps updating through the record.
- **A call that never gets a generation** (failed, or the adapter sent none) stays an ordinary tool row. **A generation with no matching call** (no SendMessage, another agent, an input not yet come) gets a standalone Messaged line at its spawn.
- **Input not yet come**: if any call of the queue still lacks its input at a generation's spawn, nothing is matched (that call might be the sender), the entry stands alone, and every input-less call then in the queue leaves it, with the call that would have matched, so neither can be taken by a later generation it didn't send. An input that came and doesn't read matches nothing and holds nothing up. The link never waits: the entry is added once and the transcript has no event that revises an entry (decision 4's rejection of `Removed`). The capture's input comes two lines before the spawn.
- **A shared name**: when two held subagents have the base's first name, nothing is matched and both the row and a standalone line show.
- **Bounded widening.** `agents-air-background-work` links only "from structured data alone, never guessed"; the user widened that for this case alone. It stays structured: an exact tool name, an exact recipient equal to a unique held name, an exact message text, matched only against calls the conversation reported in the same turn before the spawn, with order used only between calls that are otherwise identical. It is Claude's alone (`_meta.claudeCode` and the generation id are `claude-agent-acp`'s); Codex and every other agent never fill `sends_message`, so their Messaged lines stand alone, unchanged. The subagent-to-call link (`Child.call`) is untouched.

**Drawing.** `ChatModel::tool_line` asks first whether a message entry of the list names the call (the list keeps an index from call id to message entry in its `Facts`, updated with `Added` and cuts, and read again when older entries come in front); if so the call's row is `ToolLine::Messaged(MessageLine)`, drawn as decision 6's line: inert, `Messaged NAME` with the resume's task, no status, description or spinner; the call's own status, result and sheet aren't shown, and its press goes to `LinePress::Conversation(thread)`, as a linked Skill call's row is drawn as the subagent line. *Rejected:* the call carrying the thread (a field on `Entry::Tool`, revised after its `Added`): it changes a shipped entry kind and needs a revision, where the new entry kind takes one optional field at its single `Added`.

### 7. The press

Both lines, and a SendMessage row drawn as a Messaged line (decision 6a), press to `LinePress::Conversation(thread)`, the press a linked subagent line already has: the model shows the child (sending `AGENT_WATCH`), as choosing it from the conversation menu does. Every child with a record has a log to show, a short one starting with the trim marker, and a line whose record went (a clear) went with it. Neither line has a sheet, so neither is a stop of Previous and Next Tool Call, and like a step group's summary line they add no keyboard stop: Next and Previous Subagent reach every subagent in spawn order already. Named elements `subagent:ENTRY` and `subagent-message:ENTRY` (beside `tool:ENTRY`) let the debug hooks press them; a call's row drawn as a Messaged line stays `tool:ENTRY`, as a linked Skill call's row does. Having no sheet, such a row is no stop of Previous and Next Tool Call either.

### 8. Step groups (decided by the user, 2026-12-18: the group stays live)

- A shown live line is `Role::Step { drawn: true, pending: None }`, so it joins its turn's run like a tool call (B3: the line and `echo done` form one group; B5: the two lines form `Took 2 steps`). `Context::child_runs(id)` also answers true for a spawn entry whose child is live, so a group holding the live line of a running subagent stays `Live` after its turn ends, as decision 6 of `agents-air-background-work` keeps a linked call's group live; Claude's background subagents (B4) thus hold their group open with a spinner until they end. Such a group stands for the working row, and takes the agent's own turn's words, only while it is the newest run of a working turn (`StepRun::turn`); held live anywhere else it is a spinning `Working…` group beside the ordinary working row (review S1). Its spinner and the line's shimmer need the motion clock after the turn ended, so the view wants it while the shown list has a group whose summary spins (`ChatList::steps_moving`; review S2, "Motion only while an agent works"). A subagent holds its group live only while the session can still report on it (`Context::reports`: the phase `Live` and the session open): once it is lost, broken, or ended, no event will end the record, so the group reads as over and the clock stops, and a respawn that finds the subagent running holds it live again (review S5). A shown subagent's own working row follows the same check.
- A shown Messaged line is also a step, but `child_runs` answers false for it: it is inert, so its group's liveness is its turn's and its other members'. A SendMessage row drawn as one is the same one step (the call's), live only while its call is pending, and never failed, since a call that failed stays its tool line (decision 6); its entry is `Skip`.
- Each line counts as one step and never as a failed one: the summary's failures stay its tool calls'.

*Rejected:* the line as a `Cut`, standing between groups: a turn that starts two subagents and runs a command would show three lone lines and break the "steps of a turn" reading the reference's Chain of Thought gives.

### 9. Replays

- **A muted replay** (a continue into a kept log) adds no record (decision 14 of `agents-air-background-work`) and so no entry of either kind; the kept log's live entries name the live child's thread, whose record the checkpoint kept. Nothing needs to find "the live child it was": the lines name a `ThreadId`, never an ACP session id, and a replayed child's made-up id `ROOT:replay-subagent:TOOLUSEID` never reaches a line.
- **A shown replay** (a fresh log) adds the record and the spawn entry where the spawn comes (B7: after the replayed user message, before the root's later calls); the child stays `Running` until its `subagent_state_update` at the replay's end, so its line and its group spin until then, as the record already does in the menu. A resume of a replayed child within the replay (its id or a generation of it, decision 3a) adds a message entry at its place, as live. Whether Claude's `session/load` replays a resume at all, and under which id, is not captured (B7 holds none, and the SendMessage capture has no load); task 5.1's real-agent check records it here. A replayed generation of a made-up replay id resolves like any other, by decision 3a's exact form only. Decision 6a's match runs in a shown replay as live, on the replayed calls' `_meta` and input if the replay sends them; if it doesn't, the replayed resume stands alone. A replay has no turns of Brindle's, so each replayed user message empties the calls as a turn's start does. A muted replay adds no entry, so matches nothing.

### 10. Trims, rewinds, clears, bounds

- **A trim** of the parent's log may drop either entry; the subagent is still in the menu and Next Subagent. A trim that drops a linked SendMessage call but keeps its message entry leaves the entry drawing itself at its own place (decision 6); one that drops the entry first leaves the call an ordinary row. A subagent's own log trims its nested spawns' entries the same way.
- **A rewind** cuts the entries from its point on; `forget_children` ends the subagents and keeps the records with their logs, so an earlier line still opens its conversation, and a subagent whose line was cut stays in the menu, as today. The records can't follow the cut: a subagent spawned before the point may have worked after it.
- **A clear** cuts the entries, the records, and the logs together.
- **A cut** of a subagent log's newest entry (`Entry::cut_to`): both kinds are far under `LEAST_CUT`, so a log's cut never changes one; for any smaller bound the spawn entry stays as it is and the message entry keeps the start of its name and task.
- **Bounds** (`acp/limits.rs`): the spawn entry's measure is a constant (its type and a `u32`); the message entry's is its type, a `u32`, at most `MAX_CHILD_NAME` of name and at most `MAX_CHILD_TASK` of task, escaped. Both are well under `ENTRY_LIMIT` and `MAX_EVENT`, and limits rows pin each. The message entry's optional `call` adds a bounded id. `Children.messages` is bounded by `MAX_MESSAGE_CALLS` calls of at most `MAX_CHILD_NAME` and `MAX_CHILD_TASK` each, and is not checkpointed (decision 6a). Nothing is added beside the logs in the checkpoint, so `LARGEST_CHECKPOINT` doesn't move from its 86,480,053 bytes (85,003,445, with 7,040 for Brindle's MCP server's starts, 1,469,472 for its held calls, and 96 for the sent files' store), 14,183,243 under `MAX_CHECKPOINT_LEN`: entries count within `LOG_LIMIT`, `CHILD_LOG_LIMIT`, and `SHORT_LOG_LIMIT`, each of which it already holds twice, since the measure counts `ENTRY_FRAMING` an entry. A spawn entry measures about what the smallest entries already do (an empty thought), so the limits tests check that it too is stored within twice its measure. The test that pins the figure is the check.

### 11. Wire and state (`process R4`–`R6`, `R15`; `R1`–`R3`, `R12`)

Client protocol 4 and its transcript are unreleased (`v0.3.0` predates them), and the user treats them as amendable in place: both entry kinds join protocol 4 with no new version and no `Welcome` flag, and nothing is marked as a migration.

- **Versions that meet**: a core and a Brindle of this change read them. A protocol 4 client of an older dev build can't decode `"type":"subagent"` or `"type":"subagent_message"` and says it can no longer show the session until it is updated: the accepted risk `agents-clear-rename` decision 2 and `agents-air-background-work` decision 14 took for their kinds.
- **Pinned**: fixtures `added-subagent.json` (`{"entry":{"thread":1,"type":"subagent"},"event":"added","id":4}`), `added-subagent-message.json` (with a task), `added-subagent-message-bare.json` (without) and `added-subagent-message-call.json` (with a task and a call), the cut, fold, and page tests, fuzz cases in `fuzz.rs`, and the core's transcript tests replaying B3, B5, B6, B7, B11 and the resume capture with the entries in place. Existing fixtures stay byte for byte.
- **The checkpoint** writes the entries inside the log they belong to, as any entry. Its decoder refuses either kind naming a thread at or above the checkpoint's next thread id, as it refuses a thread not below the next, and a message entry whose name passes `MAX_CHILD_NAME`, whose task passes `MAX_CHILD_TASK`, or whose `call` names an entry at or after its own in the same log, or a held one that isn't a tool call (`refuses what this core wouldn't write`). A `call` naming an entry the log no longer holds is accepted: a trim drops it legitimately. The checks run on the logs as restored, a checkpoint's later segments folded in, since a segment holds `Added` events. No generation id is stored: the reducer's `sessions` map keeps only announced ids, as today, so the checkpoint's form of it doesn't change.
- **A core restart** restores the entries with their log; **a Brindle crash** reattaches and the main page carries them with the records; **an upgrade** moves the log as today. The holder sees opaque bytes (`process R1`).

### 12. ACP v2 (`agents-acp-v2`)

v2's `subagent_update` announces a child too. That change adds the same entries the first time it keeps a v2 child's record and at a v2 resume, by the same calls in `children.rs`; nothing here is gated on the version: the entries are the transcript's, and each ACP version's implementation reaches them through the same reducer calls, with no version check beside them.

### 13. The dump

Each spawn entry prints as one entry line `subagent thread=N name="NAME" state=STATE[ task="TASK"][ linked]`, `STATE` in the `--- child` line's words (`running`, `blocked`, `completed`, `failed`, `cancelled`, `disconnected`, `other:NAME`) and `TASK` the record's whole task; each message entry as `subagent-message thread=N name="NAME"[ task="TASK"][ call=ID]`, `NAME` and `TASK` the entry's own (decision 3b) and `ID` its SendMessage call's entry id (decision 6a), whose own tool line is printed as before. The e2e cases read the lines, their state and tasks without a pointer. `docs/reference/debug-hooks.md` documents both and the `subagent:ENTRY` and `subagent-message:ENTRY` elements.

## Design system

Reference URLs are at the pinned commit (`ui/README.md`, "Reference").

| Part | Follows | Difference | Kind |
| --- | --- | --- | --- |
| A subagent's live line | Subagent (https://ui.shadcn.com/docs/ai-elements/radix/subagent): a `TraceLine` with `TraceIcon` lucide `bot`, `TraceTitle` the subagent's name, `TraceDescription` its state's word, `status="running"` while it runs or waits and `"error"` when it failed | a press shows the subagent's conversation where the reference opens a `TraceCollapsibleContent` with its calls | approved: the user's decision of 2026-12-06 ("A child replaces the conversation"), the same difference `agents-air-background-work` approved for a linked call's line (its open question 1) |
| The task beneath the live line | Subagent's details variant, which puts the task in the collapsible content | the task is a second line of the trigger, cut to one line, since the content is replaced by the conversation | approved: the user's answer of 2026-12-18 (show the task as sent, one line) |
| The Messaged line | the same `TraceLine` parts, with no status | a line for a message to a subagent, which the reference has no counterpart for; it is the same parts with a title of Brindle's (`Messaged NAME`) | approved: the user's answer of 2026-12-18 (an inert line at each resume, pressing opens the conversation) |
| A SendMessage row drawn as the Messaged line | the same `TraceLine` parts as the Messaged line, in place of the call's tool line | a call's tool line replaced by a line for what it did, as a linked Skill call's row is drawn as the subagent line | approved: the user's decision of 2026-12-18 (the Messaged line replaces the SendMessage row) |
| Two small additions to `brindle-ui` for the task beneath a line (G46) | `Marker::repeats_a_press`, `TraceLine::also_described` and `Tool::also_described`: the task is a second line that a press shows the subagent from, and the line's accessible description names it | the reference's content is replaced by the conversation, so the task has to be pressable and spoken on its own | approved: the user's answer of 2026-12-24 (one button per subagent line, the task as its description) |
| The lines in a step group | Chain of Thought, as `agents-tool-steps` draws steps (https://ui.shadcn.com/docs/ai-elements/radix/chain-of-thought) | — | follows (unchanged parts) |

The lines compose the Trace parts `brindle-ui` already has for tool lines. Gap G46 is the three small additions above (`Marker::repeats_a_press`, `TraceLine::also_described`, `Tool::also_described`); nothing visible changes, and the user approved it on 2026-12-24 (one button per subagent line, the task as its description; `design R3`, `R8`).

## Risks / Trade-offs

- [A background subagent keeps a finished turn's group open with a spinner for as long as it runs] → the same as a linked call's group today; confirmed by the user.
- [Between a forked skill's spawn and its link, the Skill call and the live line both show] → the Skill call's line is its own tool line until linked, so no subagent has two live lines; the link comes with the child's first or second update (B3, B6).
- [A streamed message is split at a spawn or a resume] → the spawn is where the agent put it; a tool call splits messages the same way.
- [A protocol 4 client of an older dev build can't read the new entries] → the accepted risk of unreleased protocol 4 (decision 11).
- [Codex's placeholder task shows as if it said something] → the user chose the task as sent; Brindle doesn't judge it.
- [The generation form is the adapter's, not ACP's] → parsed in one pure function against held ids only; if `claude-agent-acp` changes it, resumes fall back to being ignored (no new child), and the capture fixture's replay test fails first.
- [A load's replay of a resume is uncaptured] → task 5.1 records it under decision 9; until then a replayed resume follows decision 3a's form like a live one.
- [A SendMessage row drawn as the Messaged line hides the call's status, result and sheet] → the user's decision; the result (`Resuming agent lister`) says nothing the line doesn't. A call that failed before its resume is never matched; one that fails after it (the capture's `completed` comes after the resume, so a late `failed` is possible) stops standing for the line: its row is its own tool row with the failure again, and the message entry draws at its own place (review N2).
- [The match rests on Claude's tool name, input fields and generation form] → exact fields only, read in the version module; if `claude-agent-acp` renames any of them nothing matches and both show, the pre-decision behaviour, and the capture fixture's replay test fails first.
- [Identical messages pair first in, first out] → only between calls whose recipient and text are equal, so a wrong pairing would put an identical line one row off; Claude resumes generations in call order.
- [An input that comes after the spawn, a shared name, or a restart mid-match] → nothing matches, and both the row and a standalone line show: the safe side.

## Migration Plan

1. Done: the brindle-windows session captured a SendMessage resume (task 0.1); decisions 3, 3a and 3b record what it shows. Task 2.1 landed on its own.
2. Groups 1 to 5 of tasks.md build in order; between groups 1 and 3 the client draws nothing for either kind (`Role::Skip`, no block), and a SendMessage call keeps its row; nothing is persisted outside the unreleased protocol and checkpoint, so a rollback is a revert. Task 2.1 (decision 3a) fixes shipped behaviour on its own and lands first, in Tier 1 (the user, 2026-12-18).

## Decided by the user

Answered 2026-12-18; each decision above is written as decided.

1. **Build the line now** (decision 1): confirmed.
2. **The line shows the name and the task** (decision 5): the task when the agent sends one, one line, exactly as sent, Codex's placeholder included; no task, no second line. Brindle never supplies or filters a value.
3. **A group holding a running subagent's line stays live** (decision 8): confirmed, as a linked call's group.
4. **One live line, plus a line at each resume** (decisions 2, 3 and 6): one live line at the first spawn, which updates again on a resume, and at each resume an inert `Messaged NAME` line at the resume's place, with the new task beneath when sent; it has no live state, and pressing it opens the subagent's conversation. A SendMessage resume is captured by the brindle-windows session (task 0.1, done 2026-12-18: commit `b4084282`); its finding is decisions 3a and 3b.

5. **The Messaged line replaces the SendMessage row** (decision 6a; answered 2026-12-18, superseding the same day's earlier answer that both show). A root SendMessage call (`_meta.claudeCode.toolName`) whose input names the resumed subagent's first name and whose message is the resume's task is drawn as that resume's Messaged line, inert, opening the subagent; several messages to one subagent each become their own line, identical ones paired first in, first out. A failed call, or one no resume matches, stays a row; a resume with no matching call, from any agent, stands alone. A name two held subagents share links nothing. This widens `agents-air-background-work`'s structured-data-only link for this case alone.
6. **Tier** (answered 2026-12-18): task 2.1, the fix of the shipped resume, goes to Tier 1 and lands first on its own; the rest of the change stays in Tier 2.
