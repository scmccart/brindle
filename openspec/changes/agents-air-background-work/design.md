# Design

## Context

See proposal.md for why. Written 2026-12-11 against `main` at `2ae31a54`, while the user was away: the user's decisions of 2026-12-06 ("Subagents in the zone") are binding, every other open question is decided as recommended below, and the user-facing calls are listed again under "Open questions for the user". The decisions are also kept in `~/.cache/claude-tasks/brindle/agents-air-background-work/decisions.md`. The user answered the open questions on 2026-12-13 (recorded there), and the captures B1–B13 came on 2026-12-11 ("Capture results"); both were folded into the decisions below on 2026-12-14, marked *Changed by the answers* or *Changed by the captures* where they replaced the first text.

This design rests on:

- **The AIR docs**, read 2026-12-11 from both main branches (claude-agent-acp and codex-acp `docs/air-extensions.md` and `docs/subagent-sessions.md`, and claude-agent-acp's `src/native-subagents.ts` for the draft's exact fields):
  - **Async tasks** (`asyncTasks`, declared by the client). Three session updates: `async_task_spawned { asyncTaskId, name, taskType, description, showInTranscript, canStop, outputFilePath?, toolCallId? }`, `async_task_progress` with only the changed fields (`description`, `summary`, `lastToolName`, `usage`, `outputFilePath`, `toolCallId`), and `async_task_state_update { asyncTaskId, state, summary? }`, `state` one of `running`, `paused`, `completed`, `failed`, `stopped`. `taskType` is `shell`, `workflow`, `monitor`, `task`, `turn` or the SDK's own value. The command's tool call carries `_meta.jetbrains.air.asyncTasks.backgrounded: true`. `_session/async_task/stop { sessionId, asyncTaskId }` answers `{stopped: bool}`. A task a subagent started is published on the child session. Claude also publishes its own turns out of a prompt (the "autonomous turn") as a task `autonomous-turn-<uuid>`, `taskType: "turn"`, named `Claude is working`, ended at the turn's result. Codex publishes background terminal commands only (`taskType: "shell"`, `showInTranscript: false`, `toolCallId` the command's), reports `stopped` when a terminal leaves its list and `failed` when its app-server exits.
  - **Native subagent sessions** (`nativeSubagentSessions` in the AIR capabilities, or ACP's `clientCapabilities.subagents`). Either signal gives an AIR client the RFD's **earlier draft**, whichever it declares: `subagent_spawned { subagentSessionId, name, task, prompt?, capabilities: {} }` on the immediate parent before any child traffic, then the child's own updates, permission requests and elicitations under the child's session id, then one `subagent_state_update { subagentSessionId, state }` on the parent, `state` one of `completed`, `failed`, `cancelled`, `disconnected`. The child's capabilities are always empty: no prompt, no targeted cancel, no close. Claude's child tool calls carry `_meta.claudeCode.parentToolUseId`, the Agent or Task call that launched the child. A forked skill is a child too, with no Agent call. The revised RFD (`subagent_update`, `session_message`) goes only to a non-AIR client declaring `clientCapabilities.subagents`, and is v2's baseline.
  - **Background subagents** (`backgroundSubagents`, ACP v1 only). Without it, Claude keeps `session/prompt` open while a subagent the turn started runs. With it, the turn ends at its result, and the subagent's updates and requests, and the parent's follow-up cycle, come after the prompt's answer. `session/cancel` with no turn interrupts Claude and reports each native child cancelled.
  - **Plan file** (`planFile`): ExitPlanMode's `rawInput` then carries `planFilePath` and no plan text, and its content carries no copy.
  - **Agent file-change report** (`agentFileChangeReport`): a per-prompt request id, answered by a `session_info_update` listing changed paths before the prompt's answer, always `declaredComplete: false`. Claude turns on SDK file checkpointing for the session and runs a dry-run rewind, up to 2 s, at each turn's end.
  - **Goal** (agent-advertised, no client capability): `initialize`'s `_meta.jetbrains.air.goal { version: 1, controlMethod: "_session/goal", actions }` (Claude `set`, `clear`; Codex `set`, `pause`, `resume`, `clear`). `_session/goal { sessionId, action, objective? }`. The snapshot in `session_info_update._meta.jetbrains.air.goal`: `{objective, status, iterations?, lastReason?, createdAt, …}` or `null`, `status` one of `active`, `paused`, `blocked`, `limited`, `complete`. A cancel doesn't clear it.
  - **ACP v2.** Claude's v2 core and Codex's v2 path serve none of async tasks, native subagents, background subagents or the plan file: v2's background lists, child sessions and plans cover them.
- **What arrives today without these capabilities** (the 0.115.1 and 2.13.0 captures): the agents advertise `asyncTasks`, `nativeSubagentSessions`, `backgroundSubagents` (Claude), `planFile` (Claude) and a `goal` object to Brindle's AIR declaration, and send none of their records because Brindle doesn't declare them. ExitPlanMode's `rawInput` already carries both `plan` and `planFilePath` (`claude-agent-acp-0.115.1-air-plan.log`), and the approved plan is a `plan_update` of `type: "markdown"`, id `plan-mode:<tool call id>`, with no path.
- **Brindle today** (`main` at `2ae31a54`):
  - `acp/v1/encode.rs` declares AIR `["diffPatch","sessionFailure","recommendedValue","loadReplayEnd"]`, `session.compaction` and `session.promptSuggestions`. Unknown session update kinds the schema crate doesn't type are read by hand from the raw JSON (`prompt_suggestions_update`, `agents-air-extensions` decision 8).
  - The reducer (`acp/reduce/mod.rs`, `update`) drops a session update whose `sessionId` isn't the conversation's. A permission request isn't checked against the session id, so a child's would land in the main log.
  - An update with no turn running is applied as an entry (`a_user_chunk_with_no_turn_running_stays_a_user_entry`).
  - One `Transcript` per agent session (`brindle-transcript`): entries, slot, turn, agent state, conversation, commands, options, plans, suggestion. `PlanBody::Markdown` already has `path`, which the plan card shows.
  - `ToolHint` is `Command | Mcp | Skill`; AIR's `subagent: true` is read and ignored (`agents-air-extensions` A10).
  - The zone's dock row holds the Breadcrumb, its end reserved for this change's dropdown (`agents-zone-breadcrumb` decision 3, gap G23 approved). The step groups (`agents-tool-steps`) group a turn's tool calls; a subagent's line is a step.
  - Client message numbers run to `AGENT_CLEAR` 69 and core numbers to `DIRS` 47.
- **The designed, unmerged changes beside this one:** `agents-air-session-management` claims client messages 70–73, core message 48, gap G24, adds `AgentAir` read from `initialize`'s AIR answer and `Welcome::manage`, and edits the same AIR declaration constant. `agents-air-codex` claims no message number, adds `planContentDelta` to the same constant, and leaves `/goal`'s state ("`PrefixPrompt`") to this change.

## Goals / Non-Goals

**Goals:**
- A backgrounded command reads as running, not finished, until its task ends, and can be stopped.
- A subagent's conversation is shown whole, in its own view, as the user decided on 2026-12-06; a request in a conversation that isn't shown is never missed.
- A turn that ends while subagents work hands the prompt back at once.
- The goal's state reaches Brindle, and the advertised controls work.
- Every decision a pure function or a GPUI-free model with unit tests; the reducer stays pure (`fcis R1`–`R3`).

**Non-Goals:**
- The agent file-change report (decision 1): a proposal-only follow-up, `agents-air-file-changes`.
- Reading or showing a task's output file, its usage or its last tool.
- Prompting, cancelling or closing one child: AIR's children allow none of it.
- Stopping all background work at once: no root cancel while no turn runs (the user's answer to open question 5, decision 8). Tasks are stopped one by one.
- ACP's revised subagent RFD and v2's forms: `agents-acp-v2` maps them onto the records here (decision 15).
- A gap's part the user hasn't approved (`design R3`); G25 and G26 were approved on 2026-12-13.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `Thread`, `ThreadId`, `Child`, `ChildState`, `ChildEnd`, `ChildLog`, `BackgroundTask`, `TaskKind`, `TaskState`, `Goal`, `GoalStatus`, `GoalAction`; `ToolHint::Subagent`; `Entry::Tool.backgrounded`; `Event::{Child, Task, TaskRemoved, Goal}`; the session state they set; fold, page, replay, encodings, fuzz | pure, shared contract | `brindle-transcript` (`event.rs`, `fold.rs`, `page.rs`, `fuzz.rs`) |
| `AGENT_WATCH` 74, `AGENT_STOP_TASK` 75, `AGENT_GOAL` 76; optional `thread` on `TRANSCRIPT`, `AGENT_PAGE`, `AGENT_FETCH`, `AGENT_PERMISSION`; `Welcome::background` | codec, shared contract | `brindle-remote-protocol` (`client.rs`) |
| The `asyncTasks` marker, the goal snapshot, the agent's goal control, the subagent hint; a child update's `claudeCode.parentToolUseId`, `rawInput.planFilePath` | pure, whole module | `brindle-remote-agent`, `acp/air.rs` |
| `subagent_spawned`, `subagent_state_update`, `async_task_*` read by hand from the raw JSON; the declaration; `_session/async_task/stop`, `_session/goal` | decoder and encoder | `acp/v1/decode.rs`, `acp/v1/encode.rs` |
| `Update::{SubagentSpawned, SubagentState, TaskSpawned, TaskProgress, TaskState}`, `Request::{StopTask, Goal}`, `Initialized.air.goal` | forms | `acp/forms.rs`, `acp/dialect.rs` |
| Routing a child's traffic to its log; links; states; bounds and drops; tasks; the goal; a plan's file; ending them at an exit or a clear; `Purpose::{StopTask, Goal}` | pure (the reducer) | `acp/reduce/` (new `children.rs`, `tasks.rs`, `goal.rs`; `mod.rs`, `info.rs`, `plans.rs`, `permission.rs`, `lifecycle.rs`, `clear.rs`), `acp/rpc.rs` |
| Bounds | pure | `acp/limits.rs` |
| Children with their logs, tasks, goal, plan files | pure | `acp/checkpoint/state.rs` |
| Watches per connection; a thread's events to its watchers; the three requests' handlers; `AGENT_CANCEL` with background work | shell (core loop handler) | `remote-agent/src/server/core/` (agent request handlers, the transcript fan-out), `policy.rs` |
| Subagents, async tasks and a goal, scripted | test support | `remote-agent/src/fake_acp/` |
| The shown conversation, the trail, the dropdown's groups and trigger, attention, next and previous, the subagent line's state, a backgrounded line, the working row of an autonomous turn, the goal's palette actions; the dump | pure, GPUI-free model | `brindle`: new `src/agent/model/children.rs`, `src/agent/model/background.rs`, `src/agent/model/goal.rs`; `src/agent/tool.rs`, `src/agent/model/{attention,sheet,dump,steps}.rs` |
| A client copy per watched thread, the requests, the palette actions | shell (entities) | `src/agent/mod.rs`, `src/agent/view.rs`, `src/actions.rs`, `src/remote/` |
| `SheetFooter`; icon `bot` | component | `brindle-ui` (`sheet.rs`, `icon.rs`) |

No crate reference changes (`ports R1`–`R3`). ACP names stay in `acp/v1/` and `acp/air.rs` (`ports R14`); `acp/air.rs` stays version-neutral. Wire envelopes stay in `src/server/client` (`types R9`). No platform code (`ports R4`, `R5`). New reducer files are reducer code, which is pure; the new app models join `fcis`'s pure modules.

## Decisions

### 1. What Brindle declares, and what it doesn't take

The AIR capabilities become `["diffPatch","sessionFailure","recommendedValue","loadReplayEnd","asyncTasks","nativeSubagentSessions","backgroundSubagents"]`, still one hand-written constant in `acp/v1/encode.rs` with its bytes pinned, for every profile and agent (`agents-air-extensions` decision 1, the user's).

- `nativeSubagentSessions` and the child routing (decision 3) land in one task: declared without the routing, a child's output would leave the root session and be dropped.
- **Not ACP's `clientCapabilities.subagents`.** Both adapters take either signal, but an agent that isn't AIR (Copilot, Antigravity, a future one) reading `clientCapabilities.subagents` would send the revised RFD, which Brindle doesn't read, and its children's output would be lost. The AIR capability reaches only the AIR adapters.
- **Not `planFile`** (decision 11): it removes the plan text Brindle already gets.
- **Not `agentFileChangeReport`.** It turns on Claude's SDK file checkpointing for every session and adds a dry-run rewind of up to 2 s before every prompt's answer, for a list both adapters mark incomplete (`declaredComplete: false`: Bash, generators and most subagents are missing). Step groups already sum each turn's `+a −r`. A proposal-only follow-up, `agents-air-file-changes`, holds it (open question 6).
- Not `sessionIndex`, `sessionRewind` (`agents-air-session-management`), `planContentDelta` (`agents-air-codex`), `rawInputRendering`, `customInstructions`, `codexHooks`.

Whichever of this change, `agents-air-codex` and `agents-air-session-management` lands later adds its capabilities to the constant the earlier one left, and moves the pinned bytes.

*Rejected:* waiting for ACP v2 for all of it. v2 is in Preview and `agents-acp-v2` is held until it leaves it; meanwhile a backgrounded command reads as finished and a subagent's text is gone (A5).

### 2. AIR's draft, not ACP's revised RFD

The proposal preferred ACP's own subagents "if the adapter lets a client that declares AIR choose". Neither does: an AIR client gets the draft whichever signal it sends. Brindle declares AIR always, so on v1 it reads the draft (`subagent_spawned`, `subagent_state_update`).

The model below is the RFD's, not the draft's: a child is a conversation with a parent, a name, a description, a work state and an end. The draft's events map onto it directly; v2's `subagent_update` (`running`, `requires_action`, `idle` with a stop reason, `unknown`), `session_message` and `session` content map onto the same `Child` record and child log in `agents-acp-v2` (decision 15).

### 3. A child conversation is a thread of the agent session

A child's traffic goes to a log of its own, a **thread** of the agent session, not into the main log:

- `ThreadId(u32)`, assigned by the reducer in spawn order from 1 and never reused within the session (`types R3`); the next id is checkpointed. `Thread` is `Main | Child(ThreadId)`; on the wire an optional `thread`, omitted for main.
- Each thread has its own `Transcript`: its own entry ids, trims, pages and fold. The main transcript holds the session's state (turn, agent, slot, options, commands, plans, suggestion) and the **child records** (decision 4); a child's transcript holds entries, its own turn (decision 5) and its own plans (a subagent's TodoWrite). Its slot, options and commands stay empty.
- The reducer factors the state the entry-making code keeps (the transcript and the open text run, `Run`) into a `Log`, and the code that makes entries from chunks, tool calls, compactions and permission requests takes the target `Log`. Session-level updates (options, commands, usage, session info, suggestions) from a child session are ignored: they're the root's to say. An update from a session that is neither the conversation nor an announced child is dropped, as today.
- Each child's `Log` is held in the reducer's `children` (new `acp/reduce/children.rs`), keyed by the ACP child session id, which never leaves the server.
- *Chosen in implementation (task 3.1):* a `Log` also holds its own tool book (tool calls and open outputs by the agent's ids, `ToolBook`), since a child's entry ids are its own and Codex's children stream command output (B11). The main log's state stays where it was (the session's transcript, its agent process's run and book), and the entry-making code takes a `Thread` and reaches the log it names through `LogRef` and `LogMut` views, borrowed from those fields for main and from the child's `Log` otherwise; so the change touches the code that makes entries and leaves the rest of the reducer's reads of the main transcript alone. A child's events go out in `Output::threads` with its thread.
- **Permission requests** are routed by their `sessionId` the same way: a child's goes into its log, and the answer names the thread (`AGENT_PERMISSION.thread`, since entry ids are per thread). The main turn isn't `Blocked` by a child's request; the child is (decision 5).
- *Chosen in implementation (task 3.2):* the reducer's type is `ThreadLog`, since `Log` already names a continue's kept or fresh log (`lifecycle::Log`). A child's waiting permission requests are held in `Rpc` beside the main log's, by thread and entry (`(ThreadId, EntryId)` to the JSON-RPC id), counted with them within `MAX_WAITING`, and answered by a new `Command::AnswerSubagent { thread, entry, option }`, refused as `Command::Answer` is; the agent's `$/cancel_request` for one records it cancelled in the child's log. A child is `Blocked` (record and log turn) while it has one waiting and runs again when none is left. A child's `user_message_chunk` (a replayed child's, B7) is kept as relayed text, never as the person's. A child's own plans and task updates are ignored until tasks 3.3 and 3.4 keep them. A parent tool use is cleaned and cut as a tool call id is before the parent's log is searched for it.
- *Chosen in implementation (a security review of task 3.2, 2026-12-14):* no announced id can take the conversation's own updates. An update on the conversation's session is taken as its own before any child lookup; a `subagent_spawned` (live or in a muted replay) naming the conversation's session, or a muted replay's child, or a muted spawn naming a live child, is refused as an update that doesn't read (the one warning per kind). A muted replay's child ids are forgotten at `loadReplayEnd` and when the load is answered. When the conversation changes (a clear, a session opened that isn't the log's, a rewind) the subagents are forgotten: a running one ends `Disconnected`, every log is dropped (a request waiting in one answered cancelled), and the ACP ids name nothing any more; thread ids go on (`types R3`). A rewind forgets them all, since no entry of the log marks a spawn to place it against the cut.
- **The child's prompt** (`subagent_spawned.prompt`) opens its log as an `Entry::Relayed`: text the agent, not the person, sent. Bounded as a text entry. *Changed by the captures:* a child with no `prompt` opens with no entry, rather than with its `task`: Codex sends no `prompt` and a placeholder `task` ("Delegated task for List files", B11), which would read as a message. Claude's live child sends no `user_message_chunk` of its own (B3), so the relayed entry is its only copy; a replayed child does send its user message (B7), and a replay's spawn carries no `prompt`.

*Rejected:* one log with a `thread` field on each entry. A subagent with a hundred tool calls would fill the main log's attach page (`PAGE_BYTES`, 256 KiB) and push the main conversation's history out of the trim budget (`LOG_LIMIT`); the client would filter every frame; and a child's open text run would interleave with the main one's.

### 4. The child record

The main transcript's session state gains `children: Vec<Child>`, set whole per child by `Event::Child { child }` (added after the others or replacing the one with its thread), as `Event::Plan` sets plans:

```rust
struct Child {
    thread: ThreadId,
    parent: Option<ThreadId>,   // None: the main conversation
    name: String,               // at most FIELD_LIMIT
    task: String,               // the draft's `task`, at most FIELD_LIMIT
    call: Option<EntryId>,      // the tool call in the parent's log that launched it, once linked
    state: ChildState,
    log: ChildLog,              // Kept | Dropped
}
enum ChildState { Running, Blocked, Ended { end: ChildEnd } }
enum ChildEnd { Completed, Failed, Cancelled, Disconnected, Other { name: String } }
```

- `subagent_spawned` adds the record `Running`, its log, and the relayed prompt. A repeat for a known child session (a resumed generation, a reload) updates its name and task and sets it `Running` again: Claude runs a child again in the same session when a SendMessage resumes it.
- `subagent_state_update` sets `Ended` with the state read; an unknown state is `Other { name }`, as `StopReason` keeps one. `Blocked` is derived, never sent by the agent: the reducer sets it while the child's log holds a pending permission request, and back to `Running` when the last is answered.
- **Links** (`call`). A child is linked to the parent's tool call that launched it from structured data only, never by guessing from order (two Agent calls in one message are common): the first update of the child session that carries `_meta.claudeCode.parentToolUseId` naming a tool call the parent's log holds, whatever its hint. Otherwise the child stays unlinked, reachable from the dropdown alone.

  *Changed by the captures:* the design first required the `Subagent` hint on the named call and had a second rule matching a pending `Subagent` call's raw `prompt` against `subagent_spawned.prompt` or `task`. Neither fits what the adapters send. Claude **never reports the Agent call on the root** (B3, B5, B7; the only Agent call seen was B8's first try, which failed with `nonExecutionKind: "automode-unavailable"` before Claude retried it unreported), so its children carry a `parentToolUseId` that names no call Brindle holds, and the prompt rule finds nothing to match. Codex's legacy children carry nothing to link by, and their `task` is a placeholder (B11). So in practice a Claude subagent is unlinked and is opened from the dropdown, and the one linked kind is a forked skill run through the Skill tool, whose child names the Skill call (B6). The first child update, a `config_option_update`, carries no `parentToolUseId`; the second on does (B3). *Changed by the answers* (open question 7, as recommended): an unlinked child has no line in its parent's log and is reached from the dropdown and Next Subagent; a line Brindle makes at the spawn is the proposal-only follow-up `agents-subagent-spawn-line`.
- **A forked skill** is a child with no Agent call. Its parent is the session that ran the Skill call, or the root for a typed one. Run through the Skill tool, the root holds a `tool_call` named `Skill` (with `_meta.jetbrains.air.skill`), and the child's `parentToolUseId` names it, so the rule above links it; the call ends with `_meta.claudeCode.toolResponse.status: "forked"`. Typed as `/NAME`, its children's `parentToolUseId` is a made-up `forked-command-NAME` that names no call, so it stays unlinked (B6).
- **A replayed child** (a `session/load`, B7) is announced with a made-up session id `ROOT:replay-subagent:TOOLUSEID`, its history (with its own user message) follows on that id, and its `subagent_state_update` comes at the end of the replay, after the root's later calls, right before `loadReplayEnd`. A shown replay therefore holds the child `Running` until the replay's end; it is linked by nothing, as the Agent call isn't replayed.
- **An agent that exits** with running children ends each `Disconnected`, the draft's own value for lost observation. A child whose `Ended` arrives for a session the reducer never announced is dropped.
- **Bounds** (`acp/limits.rs`; `railway R5`): at most `MAX_CHILDREN` (64) records; past it a new child's traffic is dropped and the main log gets one notice. A child log stays within `CHILD_LOG_LIMIT` (624 KiB measured: the user's "about 640 KiB", less what each kept log holds beside its entries, below), trimmed to `CHILD_LOG_TRIM_TO` (468 KiB) as the main log is. At most `MAX_CHILD_LOGS` (4) logs are kept, in memory and in the checkpoint alike: a fifth drops the log of the oldest ended child (its record says `Dropped`); when every kept log's child still runs, the new child keeps its record with `log: Dropped` and its traffic is counted, not kept. A child's name is cut at `MAX_CHILD_NAME` (256 bytes), its task at `MAX_CHILD_TASK` (1 KiB), and an `Other` end's name at `MAX_OTHER_NAME` (64 bytes). A child's ACP session id longer than `MAX_SESSION_ID` (1 KiB) announces nothing, as an unknown session's traffic. *Changed by the answers* (open question 8, Alternative A): these bounds replace the first ones (2 MiB logs, eight of them, `FIELD_LIMIT` strings), which didn't fit the checkpoint, so that the child logs are checkpointed within H1's 64 MiB.
  - **A child log's trim progresses.** A child's text entries (user, agent, thought, relayed) hold at most `CHILD_ENTRY_LIMIT` (128 KiB): streamed text past it continues in a new entry, as the main log's does past `ENTRY_LIMIT`, and a relayed prompt is cut there. The largest text entry, `CHILD_LARGEST_TEXT` (twice that with its framing, 256 KiB and 128 bytes), is under the trim mark, so a trim reaches it. Other entries can pass the mark only near every field's bound (a tool call, a permission request, a failure, a compaction, a message's citations: up to 2.1 MiB): *chosen in implementation (task 1.5):* a child log whose trim can't bring it within `CHILD_LOG_TRIM_TO`, because its newest entry alone passes it, is dropped as `MAX_CHILD_LOGS` drops one (its record says `Dropped`, a client showing it goes back to main, its later traffic counted, not kept). So after every step each child log is within `CHILD_LOG_LIMIT`.
  - *Chosen in implementation (task 3.3):* "the child that ended first" is kept as an order of ends in the reducer (an end's place, cleared when the child runs again). The `MAX_CHILDREN` notice is said once a session (memory only, so a restart may say it once more). A child past `MAX_CHILDREN` isn't announced, so a permission request on its session is taken as an unknown session's is, in the main log, rather than be left unanswered. A permission request from a child whose log is dropped is answered cancelled at once, with a notice in the main log, since nothing could show or answer it. "Counted, not kept" holds nothing: a dropped log's traffic is dropped. A child log's trim, like the main log's, answers cancelled a request whose entry it drops, with a notice in the child's log. Text a subagent appends to no Markdown plan its log holds is dropped without a notice, and nothing is dismissed in a child's log.
  - **What a kept log holds beside its entries** (`CHILD_LOG_STATE`, 149,632 bytes). *Chosen in implementation (task 1.5):* a child's tool calls and their open outputs go in its log's own tool book (Codex's subagents run commands that stream output, B11), and a child holds at most `MAX_CHILD_OPEN_OUTPUTS` (1) open output, where the main log holds `MAX_OPEN_OUTPUTS` (64): a newer one closes the older, whose later output isn't appended. A child's plans (a subagent's TodoWrite) are counted within `CHILD_PLANS_LIMIT` (16 KiB) as the main log's are within `PLANS_LIMIT` (4 MiB): a plan that would pass it isn't kept, and the child's log says so. Each costs the checkpoint as the main log's do, and the child transcript's own state (turn, next id, trim) is 1 KiB besides.
  - **The checkpoint.** `LARGEST_CHECKPOINT` grows by `CHILDREN_CHECKPOINT`: four logs stored at twice their measure with their `CHILD_LOG_STATE` (5,710,336 bytes), 64 records with their ACP ids and per-child state (`CHILD_STATE`, 5,248 bytes each), 32 tasks (`TASK_RECORD`, decision 7), the goal (`GOAL_RECORD`, decision 12), the plan files (`PLAN_FILES_STATE`, decision 11) and the next thread id: 6,624,448 bytes, so the bound goes from 60,384,193 to 67,008,641 bytes, 100,223 under `MAX_CHECKPOINT_LEN` (64 MiB). The records, tasks and goal are held once, in the main transcript's state; the reducer's map of children holds an ACP id, its thread and its `Log`. A limits test pins these figures, so a change to a bound changes them here too.

*Rejected:* a `Blocked` the agent sends: the draft has none. *Rejected:* keeping `prompt` on the record: it is the child log's first entry, and a record is sent whole at each change.

### 5. A child's own turn

A child's transcript gets `Turn` events so the same renderer draws its working row and its end: `Working` at its spawn, `Blocked` while a request is pending, then at its end `Ended { stop: EndTurn }` for `Completed`, `Ended { stop: Cancelled }` for `Cancelled`, and `Failed { message }` for `Failed`, `Disconnected` and `Other` ("the subagent failed", "the agent stopped reporting this subagent", "the subagent ended: NAME"). A resumed child goes back to `Working`.

### 6. The subagent's tool line

`ToolHint` gains `Subagent`, read from AIR's `subagent: true` on an Agent or Task call (Claude) or a spawn (Codex), which every AIR client gets. A closed enum still: a call is at most one hint.

The line (pure, `src/agent/tool.rs`, `subagent_line(entry, children) -> SubagentLine`):
- icon lucide `bot`;
- **status** from the linked child, not the call: `running` (spinner and shimmer, the Subagent pattern's running line) while the child is `Running` or `Blocked`, then the call's own status. With `backgroundSubagents`, Claude ends an Agent call that runs in the background long before its child, which is why the call's status can't say it;
- **description** the child's state while it isn't `Running` and differs from the call's (`waiting for approval`, `failed`, `cancelled`);
- **a press** opens the child conversation when linked (the user's decision, 2026-12-06), else the tool call's sheet as today. The tool sheet stays one Previous/Next Tool Call step away.

*Changed by the captures:* `subagent_line` takes any call a child is linked to, not only a `Subagent`-hinted one, since the linked call seen is a Skill call (decision 4): a Skill call with a linked child is drawn as a subagent's line (icon `bot`, the child's status). Because Claude doesn't report its Agent calls (B3), a Claude subagent has no line in the parent's log under this design; it is reached from the dropdown and Next Subagent, as the user chose (open question 7, answered 2026-12-14 as recommended), and a Brindle-made line at the spawn waits for `agents-subagent-spawn-line`.

A subagent's line is a step in its group (`agents-tool-steps`). A group whose turn ended but whose linked child still runs is drawn `Live` (open, spinner) until the child ends: `step_runs` takes the children and treats a member with a running child as live.

### 7. Background tasks

The main transcript's session state gains `tasks: Vec<BackgroundTask>`, upserted by `Event::Task { task }` and removed by `Event::TaskRemoved { id }`:

```rust
struct BackgroundTask {
    id: String,                  // asyncTaskId, at most FIELD_LIMIT
    thread: Option<ThreadId>,    // the child session it was published on; None: main
    name: String,
    kind: TaskKind,              // Shell | Workflow | Monitor | Task | Turn | Other { name }
    description: Option<String>,
    summary: Option<String>,
    output: Option<String>,      // outputFilePath, shown as text in its sheet
    call: Option<EntryId>,       // the tool call in its thread's log, once known
    state: TaskState,            // Running | Paused | Completed | Failed | Stopped | Lost
    stoppable: bool,             // canStop
}
```

- `async_task_spawned` adds it; `async_task_progress` changes only the fields it carries (a `toolCallId` arriving late sets `call`); `async_task_state_update` sets the state and summary. *What the captures send:* Claude's spawn carries `toolCallId`, then a progress with only `outputFilePath`, then the call's `tool_call_update` with the backgrounded marker and status `completed` (B1). Codex sends the marker first, then the spawn, whose `asyncTaskId` is the call's id, and no progress at all (B10). So the marker can arrive before or after its task, and `background_line` covers both orders. Codex's stopped command also ends its call `failed` (exit code −1). `showInTranscript`, `usage` and `lastToolName` are read and not kept: Brindle shows tasks outside the transcript either way, and nothing it draws would use them (`types R12`). An unknown `taskType` is `Other { name }`; an unknown `state` leaves the task as it was and the main log gets one notice.
- *Chosen in implementation (task 3.4):* tasks are in `acp/reduce/tasks.rs`. "The task that ended first" is kept as the order tasks ended in (`AgentSession::task_ends`, checkpointed from task 3.6), a task leaving it when it runs again or is removed. A spawn of a task already held takes it again whole and running, keeping a call it had; a progress or state update finds its task by id whatever session it comes on. A new task dropped past `MAX_TASKS` gets its own notice each time, naming it. A `turn` task drives the agent's own turn through the existing activity rule (running starts it with no prompt out, its end ends it and sends a waiting prompt), so Claude's autonomous turn reads as Codex's does. A task's call is looked up in the log of the conversation it came on.
- **`Lost`** is Brindle's: an agent that exits with running tasks has each set `Lost` (the agent can no longer say). Claude's own shutdown reports `failed` or `stopped` first.
- **Bounds:** at most `MAX_TASKS` (32); past it the oldest ended task is removed (`TaskRemoved`), and when none has ended the new one is dropped with a notice. *Changed by the answers* (open question 8): strings are cut at their own bounds, not `FIELD_LIMIT`: a name at `MAX_TASK_NAME` (256 bytes), a description and a summary at `MAX_TASK_TEXT` (1 KiB) each, the output file at `MAX_PATH`, an `Other` kind's name at `MAX_OTHER_NAME` (64 bytes). *Chosen in implementation (task 1.5):* an `asyncTaskId` longer than `MAX_TASK_ID` (1 KiB) leaves its task out rather than be cut, as a plan id past `MAX_PLAN_ID` does, since a stop names the task by it and a cut id would name another.
- **The backgrounded marker** sets `Entry::Tool.backgrounded: true` (`ToolChanged.backgrounded`, omitted when false), kept once set. *Chosen in implementation (task 2.1):* Claude and Codex both send it in an AIR namespace with no `version` (`{"jetbrains":{"air":{"asyncTasks":{"backgrounded":true}}}}`, B1 and B10), so its reader takes a namespace without `version` as version 1; another version is unread, as for every AIR record, and the other readers still require version 1. A backgrounded line (pure, `tool::background_line(entry, tasks)`): while the call's task is `Running` or `Paused`, status `running` and description `in background` (`paused` when paused); once it ends, the call's own status and, when it failed or stopped, that word as the description. A backgrounded call with no task known yet reads `in background` without a spinner.
- **The autonomous turn** (`kind: Turn`) isn't listed with the others (decision 9). It drives the zone's working row while no turn Brindle sent runs: `attention::working_row` takes the tasks, and shows the task's name (Claude's is `Claude is working`) while a `Turn` task runs and Brindle's turn is `Idle`, `Ended` or `Failed`. It has no stop in Brindle: it isn't listed, and there is no Stop All Background Work (decision 8). Claude opens one when a background command ends (its description says which, "Background command … completed (exit code 0)", B1) and when a background subagent's report is handed back (B4). Cross-reference: `agents-form-elicitation` decision 14 adds the transcript's `AgentTurn` (`Idle`, `Running`, `Stopping`) for Codex's own turn after a late answer; a running `Turn` task drives that same state (`Running` while it runs, `Idle` at its end), and the working row reads `AgentTurn` rather than the tasks.

### 8. Stopping

- **One task:** `AGENT_STOP_TASK { req, session, task }` (client 75) → `_session/async_task/stop { sessionId, asyncTaskId }` on the session the task was published on → `OK` when the agent answers `{stopped: true}`, else `ERROR` with why ("TASK had already ended", "the agent didn't stop TASK"). Refused without asking the agent when the task is unknown, ended, not `stoppable`, or the agent isn't ready. The state change comes from the agent's own `async_task_state_update`; Claude adds a `Task stopped by user: NAME.` line, which arrives as an ordinary entry. The reply waits for the agent, as `AGENT_LIST`'s does (`Purpose::StopTask`). *What the captures send:* both adapters answer `{"stopped": true}` and then the `stopped` state (B2, B10). A stop of an id already stopped, or of an id the agent never had, answers `{"stopped": false}`, not a JSON-RPC error (B2); both read as "the agent didn't stop TASK", and an error answer reads the same with the agent's message.
- **No stop of all background work.** *Changed by the answers* (open question 5, not the recommendation): Brindle offers no Stop All Background Work and sends no root `session/cancel` while no turn runs. The reducer's `cancel` stays as today, doing nothing unless a turn is `Working` or `Blocked`. A cancel during a turn still sends `session/cancel`, which Claude applies to the running children too (B8 sent one after the answer, with no turn: the child reported `cancelled`, and the background command kept running), and answers every pending permission request in the children's logs cancelled, as the main turn's are. Background subagents and the agent's own turn end by the agent's own doing.
- Neither applies to a child alone: the draft gives children no cancel (Non-Goals).

### 9. The background-work dropdown (UX; the user's dropdown, 2026-12-06, extended)

At the breadcrumb row's end, the place `agents-zone-breadcrumb` reserved (G23), a `DropdownMenu` with a Model Selector-style trigger, shown while the session holds a child or a task other than a `Turn` task. Pure (`src/agent/model/background.rs`):

- `background_menu(children, tasks, shown) -> Vec<MenuEntry>`:
  - a `Conversations` label, then `Main conversation`, then each child in spawn order, indented by depth with its parent's name in the description when it has one (`code-reviewer`, description `running · from explore`). The shown one is `checked` (the reference's radio item). Choosing one shows it.
  - a `Background tasks` label, then each task in its order, description its state and kind (`running · shell`), its summary or description as a second line when it has one. Choosing one opens its sheet (decision 10).
  - *Changed by the answers:* no `Stop all background work` item (open question 5, decision 8), so no separator after the tasks.
- **Attention** (the user's "attention crosses views"): a conversation whose log holds a pending permission request reads `Waiting for approval` in its row's mark (G21's slot, the approved addition's muted words). That's the main conversation too, while a child is shown.
- `background_trigger(children, tasks) -> String`: `1 waiting for approval` (any conversation not shown waits; counted) first; else what runs, `2 subagents running`, `1 task running`, `1 subagent, 2 tasks running`; else `Background work`.

A Badge on the breadcrumb item that waits is gap **G26**, approved by the user on 2026-12-13 (open question 3): a `Badge` `variant="destructive"` reading `waiting` after the text of each crumb (the main conversation's directory or a child's ancestor) whose conversation waits and isn't shown, beside the row's mark and the trigger. `trail` sets a `waiting` flag on each `Crumb` for it.

*Rejected:* tasks in a Sheet of their own, or a row above the prompt as plans are: a second surface for one list, when the row's end was reserved for it. *Rejected:* separate dropdowns for children and tasks: the row has one end (the user kept one dropdown with two groups, open question 4).

### 10. A task's sheet

A task with a `call` opens that call's tool sheet (`ZoneSheet::Tool`, in the task's thread: choosing it first shows that conversation). One without (a workflow, a task whose call never came) opens `ZoneSheet::Task { id }`: its name as the title, its kind, state, description, summary and output file as text. Both sheets end in a `SheetFooter` holding `Stop` (`Button` outline `sm`) while the task is `Running` or `Paused` and `stoppable`, which sends `AGENT_STOP_TASK`. A refusal shows on the zone's notice line.

### 11. The plan file

`planFile` isn't declared (decision 1). The path every client already gets in ExitPlanMode's `rawInput.planFilePath` is read by the decoder (`ToolChange.plan_file`), and the reducer keeps it per tool call id in a small map (oldest out first, checkpointed). *Chosen in implementation (task 1.5):* the map holds at most `MAX_PLAN_FILES` (8) entries, where the design first said `PLANS_LIMIT` entries (a byte bound, not a count); a call id longer than `MAX_PLAN_ID` isn't kept, since the plan id `plan-mode:<call>` that would name it is past `MAX_PLAN_ID` too; a path is at most `MAX_PATH`. So the map is at most `PLAN_FILES_STATE` (82,176 bytes) in the checkpoint (decision 4). A `plan_update` of `type: "markdown"` whose id is `plan-mode:<call>` and carries no path takes that call's path. The plan card already shows `path` (`agents-plans`). A path is kept only when absolute; the file is never read.

*Rejected:* declaring `planFile` and reading the file through the session's host: the text arrives anyway, the file sits outside the session's directories (`~/.claude/plans`), and a read would be the core's file IO for a copy Brindle has.

### 12. The goal

- **The agent's control**: `acp/air.rs`'s reader of the `initialize` answer's AIR namespace (the one `agents-air-session-management` adds as `agent_capabilities` → `AgentAir`; whichever lands later merges) gains `goal: Option<GoalControl { pause, resume, clear }>`, read only with `controlMethod == "_session/goal"` and version 1. `set` is read and not kept: Brindle sets a goal by the `/goal` prompt (below). *Chosen in implementation (task 2.1):* the control is read whether or not `capabilities` is a readable list, and the checkpoint's `air` record keeps it as `goal: [actions]` (left out with no control), so a restarted core still offers the actions; `GoalSnapshot` lives in `acp/air.rs` beside its reader, and an unknown action name in the list is skipped.
- **The snapshot** `session_info_update._meta.jetbrains.air.goal` is read (`AirRecord<Option<Goal>>`) and taken out of the update before the rest is kept (`agents-air-extensions` decision 12). `Goal { objective, status: GoalStatus, tokens: Option<u64>, budget: Option<u64>, seconds: Option<u64>, actions: Vec<GoalAction> }`, `GoalStatus` `Active | Paused | Blocked | Limited | Complete`, `GoalAction` `Pause | Resume | Clear` (the advertised ones). `null` clears. A snapshot with an unknown status or no objective is `Unread` and changes nothing. The objective is cut at `MAX_GOAL_OBJECTIVE` (4 KiB; open question 8). `Event::Goal { goal: Option<Goal> }` sets the main transcript's `goal`, emitted only on a change.
- *Changed by the captures:* the design first kept `iterations` and `lastReason`; neither adapter sends them (B9, B12), so they're gone. Claude's snapshot is `{objective, status, controlMethod}` only, and stayed `active` after the goal was met, until `clear` sent `null` (B9). Codex's adds `tokenBudget` (`null` or a number), `tokensUsed`, `timeUsedSeconds`, `createdAt` and `updatedAt` (milliseconds since the epoch), which become `budget`, `tokens` and `seconds`. Codex sent **an older `active` snapshot again** after a resumed turn's `complete` (B12), so the reader also reads `updatedAt` (`forms`' `GoalSnapshot.updated`, not on the transcript's `Goal`), and the reducer keeps the last applied snapshot's and ignores one whose `updatedAt` is earlier. A snapshot without `updatedAt` (Claude's) is always applied; `null` always clears, and resets the kept time.
- **Setting** stays `/goal OBJECTIVE` as a prompt, as today and as `agents-air-codex` keeps it. Both adapters turn it into their goal.
- **Pause, resume, clear**: `AGENT_GOAL { req, session, action }` (client 76) → `_session/goal { sessionId, action }` → `OK` or `ERROR`; refused unless a goal is held and the agent advertised the action. Palette actions `Pause Agent Goal`, `Resume Agent Goal`, `Clear Agent Goal`, listed only when they'd be accepted (`Pause` while `Active`, `Resume` while `Paused`). *What the captures send:* Claude advertises `set` and `clear`, Codex all four (B9, B12). Codex answers each action `{}` and sends the new snapshot; Claude answers an action it doesn't take with `-32602` ("goal action must be \"set\" or \"clear\""), which Brindle never sends since it isn't advertised. Any result reads as `OK`, an error as `ERROR` with the agent's message.
- **Shown**: the goal's line in the plans area, gap **G25**, approved by the user on 2026-12-13 (open question 2), *changed by the answers* to drop iterations and the last reason: the Plan pattern's line first in the plans area, lucide `target`, title `Goal: OBJECTIVE`, description the status followed by Codex's tokens and time when sent (`active · 6149 tokens · 17s`, `of BUDGET` after the tokens when a budget is sent), `status="running"` while `Active`, no content when open and no buttons (the palette has the controls). Pure: `goal_line(goal) -> GoalLine` in `src/agent/model/plans.rs`' neighbourhood (`src/agent/model/goal.rs`).
- **`/goal`'s state** (`agents-air-codex` decision 5 left `PrefixPrompt` here): if `agents-air-codex` has landed, `CommandAction` gains `PrefixPrompt`, and `/goal`'s suggestion row reads `On` while a goal is held and not `Complete`. If it hasn't, this item waits for it.

### 13. Showing a child (the user's decisions, 2026-12-06)

Pure, `src/agent/model/children.rs`; the view composes it.

- **The shown conversation** is the zone's `Shown { Main | Child(ThreadId) }`, client state (each window chooses), not on the wire. Showing a child sends `AGENT_WATCH { thread }`, and the zone draws that thread's copy with the same renderer (messages, tool lines, step groups, sheets, the dump). Back to main sends `AGENT_WATCH { thread: None }`. Each conversation keeps its own scroll position: the zone keeps a `MessageScroller` state per thread it showed, until the thread's record goes.
- **The trail** (`trail(children, shown) -> Vec<Crumb>`): the directory, then the shown child's ancestors and itself, the shown one the current page, the others links. Past three crumbs the middle is the ellipsis item (`dir › … › parent › child`). With main shown, the directory alone, as today. Each crumb carries `waiting` while its conversation isn't shown and holds a pending permission request (G26, decision 9).
- **The prompt input is hidden** while a child is shown: AIR's children can't be prompted (`capabilities: {}`). Focus goes to the conversation. A permission row in the child is answered as in main.
- **Next and Previous Subagent** step through the children in spawn order; from main, Next shows the first and Previous the newest; at either end they stay put, as Previous and Next Tool Call do. **Back to Main Conversation** shows main.
- **A child whose record goes** (a clear) or whose log is `Dropped` while shown returns the zone to main, with a notice for the dropped log ("This subagent's conversation was too long to keep"). Choosing a `Dropped` child shows that notice and stays.
- **The dump** prints `--- shown main` or `--- shown thread=N name="…"` after the `--- agent` line, one `--- child thread=N parent=main|N name="…" state=running|blocked|completed|failed|cancelled|disconnected|other:NAME [call=ENTRY] [log=dropped]` per child, one `--- task id="…" kind=… state=… [thread=N] [call=ENTRY]` per task, and `--- goal status=… [tokens=N] [budget=N] [seconds=N] objective="…"`; then the shown thread's entries as today.

### 14. Wire and state (`process R4`–`R6`, `R15`; `R1`–`R3`, `R12`)

Client protocol 4 and its transcript are unreleased (`v0.3.0` predates them; `brindle-transcript`'s crate doc). This change amends them in place:

| Message or form | Number | Direction |
| --- | --- | --- |
| `AGENT_WATCH { req, session, thread? }` | 74 | client → core |
| `AGENT_STOP_TASK { req, session, task }` | 75 | client → core |
| `AGENT_GOAL { req, session, action }` | 76 | client → core |
| `thread` on `TRANSCRIPT`, `AGENT_PAGE`, `AGENT_FETCH`, `AGENT_PERMISSION`; `Welcome::background` | — | optional, omitted when unset |
| events `child`, `task`, `task_removed`, `goal`; `ToolHint::Subagent`; `backgrounded` on `tool` and `tool_changed`; `children`, `tasks` and `goal` in a page's session state | — | transcript |

**Numbering.** `agents-air-session-management` claims client 70–73 and core 48; `agents-air-codex` claims none. This change takes 74–76 and no core number, so the three can land in any order; whichever lands later checks the numbers still free and renumbers if another change took them. The same holds for gap ids: G24 is session-management's, G25 and G26 are this change's. *Checked in implementation (2026-12-14), on the base branch (`agents-air-session-management` at `0a902da0`, with `main`'s `agents-usage-ledger` merged):* client messages run `AGENT_CLEAR` 69, `AGENT_REWIND` 70 to `AGENT_RENAME` 73, `AGENT_REPLY` 77 and `USAGE` 78; core messages run to `AGENT_FORKED` 48 and `USAGE_LEDGER` 49. 74–76 are still free, so the numbers stand, and this change still takes no core number.

- **`AGENT_WATCH`** is answered by `AGENT_PAGE` frames (with its `req` and `thread`) holding the thread's newest page, as an attach's page, then the thread's live `TRANSCRIPT`s; `thread` absent stops and answers `OK`. One watched child per connection and session; a later watch replaces the last. Refused (`ERROR`) for an unknown thread or a `Dropped` log. The watch is the connection's: a core restart or a reattach drops it, and the client sends it again after its attach for the conversation it shows.
- **A thread's live events** go only to its watchers; the main transcript goes to every attached client, as today, so child records and attention reach every window.
- **`AGENT_FETCH`** and **`AGENT_PERMISSION`** with a `thread` name that thread's entries.
- **The envelopes** (`TRANSCRIPT_ENVELOPE`, `AGENT_PAGE_ENVELOPE`) grow by `"thread":4294967295,` (20 bytes, to 54 and 103), so an event that fits a main frame fits a thread's (`acp::limits` I1). *Chosen in implementation (task 1.4):* until group 4, the core's `WELCOME` says `background: false` (`policy::offers_background`), and a client that sends the requests anyway gets what is true of a core with no threads, tasks or goal: a watch of main `OK`, a watch, fetch or permission answer naming a thread "session N: no subagent thread T", a stop "session N: no background task ID", a goal action "session N: the agent has no goal" (`policy::BackgroundRefusal`). The client drops a `TRANSCRIPT` or `AGENT_PAGE` with a `thread` until it watches.
- **`Welcome::background`** says the core takes the three messages and threads; a client offers none of it to a core without it, so a Brindle meeting an older dev core on a remote endpoint offers nothing that core refuses. The three join `policy::AgentRequest` for the by-name refusal below protocol 4.
- **An older protocol 4 client of the same unreleased series** attached to the session can't decode `child`, `task` or `goal` (`Event::from_value` refuses an unknown kind): its zone says it can no longer show the session until it is updated, the accepted risk of `cleared` (`agents-clear-rename` decision 2).
- Each new form gets a fixture under `transcript/tests/fixtures/v4/` or `remote-protocol`'s client fixtures, a fuzz case and fold or codec tests. Existing fixtures stay byte for byte. `acp/limits.rs` gains rows for each event (`Child`, `Task`, `Goal` within `MAX_EVENT`), the bounds of decision 4 and 7, and the checkpoint's new largest size.
- **The ACP side** is read leniently: an `async_task_*` or `subagent_*` update that doesn't read is ignored with one notice per kind, never a failure of the session (`railway R5`), and a property test feeds each reader arbitrary JSON. *Chosen in implementation (tasks 2.2, 2.3):* the decoder gives `Update::Unreadable { kind }`, and the reducer warns once a session per kind, the kinds warned about held as `unplaced` is (not checkpointed, so a restart may warn once more); a task state Brindle doesn't know is such an unreadable `async_task_state_update`, so it shares that kind's one notice; ids must be non-empty strings, `name` and `task` (and a task's `name` and `taskType`) are required, and an optional field of another type makes the update unreadable. The `toolCallId` Codex adds to `async_task_state_update` (B10) is read nowhere: its spawn carried the same id.

**State.** The checkpoint (`checkpoint/state.rs`) gains the children (records, ACP session ids, the at most four kept logs and their open runs; decision 4), the next thread id, the tasks, the goal, the plan files map. The watches aren't checkpointed.
- **A core restart** restores them; clients reattach and watch again. A child's traffic during the restart is lost with the rest of the agent's output, as today.
- **A Brindle crash** reattaches: the main page carries the child records, tasks and goal; the shown child is watched again.
- **An upgrade** moves the log as today. An unreleased checkpoint format has no older reader to keep.
- **A clear** (`Event::Cleared`) also cuts the children, their logs, the tasks and the goal; the thread ids go on counting. A client showing a child goes back to main.
- **A continue** (`session/load`) replays children as live traffic: a shown replay rebuilds records and logs; a muted replay counts their traffic with the rest, and its `subagent_spawned` adds no record (the kept log already holds the live children, under other ACP ids). *Changed by the captures:* Claude's AIR replay does re-announce each child, under a made-up id `ROOT:replay-subagent:TOOLUSEID`, with the child's history and its end at the replay's end (B7, decision 4).

### 15. ACP v2 (`agents-acp-v2`)

v2 serves none of these AIR forms. That change maps v2's own onto what this change adds, and its design should say so:
- v2's `subagent_update` onto `Event::Child` (`running` → `Running`, `requires_action` → `Blocked`, `idle` with its stop reason → `Ended`, `unknown` → `Ended { Disconnected }`), `session_message` onto the child log's relayed entry, `capabilities.cancel` and a promptable child onto new `Child` fields with the prompt input shown for a promptable child (the user's "a child that can be prompted keeps the input");
- v2's `background` list onto `BackgroundTask`, its per-item cancel onto `AGENT_STOP_TASK`;
- v2's plan files onto `PlanBody::Markdown.path`.

The thread model, the watch, the dropdown and the trail don't change. Nothing here is gated on the version.

## Design system

Reference URLs are at the pinned commit (`ui/README.md`, "Reference"); "follows" means no difference.

| Part | Follows | Difference | Kind |
| --- | --- | --- | --- |
| A child conversation | the zone's conversation as drawn today (Message, Tool, Chain of Thought, Confirmation, Sheet) | — | follows (unchanged parts) |
| The trail | Breadcrumb (https://ui.shadcn.com/docs/components/radix/breadcrumb): `BreadcrumbLink` for the directory and ancestors, `BreadcrumbPage` for the shown one, `BreadcrumbEllipsis` past three | — | follows; `agents-zone-breadcrumb` built the parts |
| The background-work dropdown | DropdownMenu (https://ui.shadcn.com/docs/components/radix/dropdown-menu) with `DropdownMenuLabel` groups, `DropdownMenuRadioItem` for the conversations, a separator; its trigger as Model Selector's (https://ui.shadcn.com/docs/ai-elements/radix/model-selector), as the footer selects | the row's end (approved G23); a row's description line (the crate's existing addition); `Waiting for approval` in the mark slot | follows; G21's mark, a new use of the approved addition |
| A subagent's line | Subagent (https://ui.shadcn.com/docs/ai-elements/radix/subagent): a `TraceLine` with `status="running"` while the child runs, lucide `bot` | a press opens the child conversation, where the reference opens a `TraceCollapsibleContent` holding the child's calls | approved: the user's decision of 2026-12-06 ("A child replaces the conversation"); flagged in open question 1 |
| A backgrounded command | Tool line (https://ui.shadcn.com/docs/ai-elements/radix/tool): `running` and `in background` as its description | — | follows |
| The working row of an autonomous turn | the working row, a Marker with shimmer (https://ui.shadcn.com/docs/components/radix/marker), as today | — | follows (unchanged part) |
| A task's sheet and Stop | Sheet (https://ui.shadcn.com/docs/components/radix/sheet) with `SheetFooter` holding a Button (https://ui.shadcn.com/docs/components/radix/button) outline `sm` | over the zone (approved G15); `brindle-ui`'s Sheet gains the reference's `SheetFooter` | follows |
| Palette actions | Command (https://ui.shadcn.com/docs/components/radix/command) rows | — | follows |
| **The goal's line** | none: no AI Elements pattern shows a standing objective. The Plan pattern's line (https://ui.shadcn.com/docs/ai-elements/radix/plan) first in the plans area, lucide `target`, title `Goal: OBJECTIVE`, description the status and Codex's tokens and time when sent (`active · 6149 tokens · 17s`), `status="running"` while `Active`; no content and no buttons (the palette has the controls) | a Plan line holding a goal; `target` in place of `route` | **gap G25, approved 2026-12-13** (without iterations or a last reason, which no agent sends); marked and listed in `ui/README.md` |
| **Attention on a breadcrumb item** | none: shadcn's Breadcrumb has no badge. A Badge (https://ui.shadcn.com/docs/components/radix/badge), `variant="destructive"`, reading `waiting`, after the item's text | a Badge inside a `BreadcrumbItem` | **gap G26, approved 2026-12-13**; marked and listed in `ui/README.md` |

Brindle additions: G25 and G26, each marked where it is built and listed in `ui/README.md`. `SheetFooter` is the reference's part. `bot` and `target` are lucide icons.

## Capture requests

Real agents aren't run here. Each request is for the brindle-windows session with `scripts/capture-air.py` (extended by task 1.1 with these scenarios and a `--declare` of this change's capabilities), against claude-agent-acp 0.117 or later and codex-acp 2.13 or later, in a throwaway directory, each log at `remote-agent/tests/fixtures/acp/<agent>-<version>-air-<name>.log`, scrubbed as the existing ones. Record every line both ways, as the existing logs do.

- **B1 `bg-bash`** (Claude; tasks 2.3, 3.4). Prompt "Run `ping -n 20 127.0.0.1` in the background with Bash's run_in_background, tell me you started it, and end your turn." Wait 30 s after the prompt's answer. Needed: the `async_task_spawned` fields (`taskType`, `toolCallId`, `outputFilePath`, `canStop`, `showInTranscript`), the backgrounded marker's message and its order against the spawn, progress and state updates, the autonomous turn task (`autonomous-turn-…`) and what Claude says out of a turn when the command ends.
- **B2 `bg-stop`** (Claude; task 4.3). As B1 with a 120 s command; 5 s after the answer send `_session/async_task/stop` for its id; then again for the same id, and for `nope`. Needed: each answer, the `stopped` update, the `Task stopped by user` line.
- **B3 `subagent`** (Claude; tasks 2.2, 3.2). Prompt "Use the Agent tool with the Explore subagent to list the files in this directory and report their names. Then run `echo done` with Bash yourself." With an account setting that asks for Bash, so the parent's request is captured; and a second run where the subagent is told to run `echo child` with Bash, so a child's permission request is captured; answer both allow. Needed: `subagent_spawned`'s fields (is `prompt` sent, what `name` and `task` hold), whether the child's updates carry `_meta.claudeCode.parentToolUseId` and from which update on, the child permission request's `sessionId`, the Agent call's own updates and status, `subagent_state_update`, and the order against the prompt's answer.
- **B4 `subagent-background`** (Claude; tasks 3.2, 3.5). Prompt "Start a background Explore subagent (run_in_background) to count the lines of every file here, and end your turn without waiting." Wait for its end. Needed: that the prompt answers before the child ends with `backgroundSubagents`, the child's traffic after it, the follow-up cycle's updates, and whether an autonomous turn task frames it.
- **B5 `subagent-parallel`** (Claude; task 3.2). Prompt "In one message, start two Explore subagents: one listing `*.txt` files, one listing `*.md` files." Needed: that each child is linked to its own Agent call unambiguously (decision 4's rules).
- **B6 `forked-skill`** (Claude; task 3.2). A project skill with `context: fork` (the script writes it), typed as `/NAME`, then run by Claude through the Skill tool. Needed: the child's announcement, its parent, and whether anything names the Skill call.
- **B7 `subagent-load`** (Claude; task 3.6). `session/load` of B3's conversation in a new agent. Needed: whether the AIR form replays `subagent_spawned` and the child's history, and the state update's place.
- **B8 `subagent-cancel`** (Claude; task 4.3). B4's prompt; after the answer, with the child running, send `session/cancel` for the root. Needed: the answer, each child's `cancelled`, and that background commands keep running.
- **B9 `goal`** (Claude; task 3.7). `/goal Make notes.txt list three fruits` as a prompt; after two turns `_session/goal clear`; then `_session/goal pause` (not advertised). Needed: the advertisement, each snapshot (fields present, `iterations`, `lastReason`), the `null`, and the refusal.
- **B10 `bg-terminal`** (Codex; tasks 2.3, 4.3). Prompt "Start `ping -n 60 127.0.0.1` as a background terminal and end your turn." Then `_session/async_task/stop` for it. Needed: Codex's spawn fields, the marker's order, the stop's answer, the end state.
- **B11 `subagent`** (Codex; task 3.2). Prompt "Spawn a sub-agent to list the files here and report back." Needed: the legacy contract's fields (`task`), whether anything links the child to the spawn call, a child's command as a task on the child session.
- **B12 `goal`** (Codex; task 3.7). `/goal …` as a prompt, then `_session/goal` `pause`, `resume`, `clear`. Needed: each snapshot and answer.
- **B13 `others`** (Copilot, Antigravity; task 1.2). The `bash` and `suggestion` scenarios with this declaration. Needed: that they ignore the new capabilities, as they ignored the last ones.

### Capture results (2026-12-11)

Captured by `scripts/capture-air.py --declare background` against claude-agent-acp 0.117.1, codex-acp 2.14.0, Copilot 1.0.124 and Antigravity 1.5.27. The logs are `remote-agent/tests/fixtures/acp/<agent>-<version>-air-<scenario>.log`. B7 is `…-air-subagent-load.log`. B13 is `…-air-background-bash.log` and `…-air-background-suggestion.log`, named apart from the older `bash` and `suggestion` captures. The account's default mode was `auto`, and B3 asked for Bash through a project `.claude/settings.json` with `permissions.ask: ["Bash"]`. The findings that differ from the design, or that it left open:

- **B1 spawn (Claude).** In order, a background Bash sends:
  - `tool_call`, then `tool_call_update` with `_meta.jetbrains.air.commandTitle`;
  - `async_task_spawned {asyncTaskId, name, taskType: "shell", description, showInTranscript: false, canStop: true, toolCallId}`;
  - `async_task_progress {asyncTaskId, outputFilePath}` (no output text);
  - the `tool_call_update` marked `_meta.jetbrains.air.asyncTasks.backgrounded: true`, with status `completed`.
  The marker comes after the spawn. When the command ends, out of a turn: `async_task_state_update {state: "completed"}`, then `async_task_spawned {asyncTaskId: "autonomous-turn-…", taskType: "turn", name: "Claude is working", description: "Background command … completed (exit code 0)"}`, that turn's tool calls and text, and its `async_task_state_update {state: "completed"}`.
- **B2 stop (Claude).** `_session/async_task/stop` answers `{"stopped": true}`, then `async_task_state_update {state: "stopped"}` and a chunk. Again for the same id, and for `nope`, it answers `{"stopped": false}`, **not an error**.
- **B3 subagent (Claude).**
  - **The Agent call is not reported on the root session at all** (no `tool_call`, no update).
  - `subagent_spawned {subagentSessionId, name, task, prompt, capabilities: {}}` carries `prompt`, the same text as `task`, and no tool call id.
  - The child's updates come on the child's own `sessionId`. Each carries `_meta.claudeCode.parentToolUseId` (the unreported Agent call's id) from its second update on; the first, a `config_option_update`, has none.
  - A child's permission request carries the **child's** `sessionId`, the parent's the root's.
  - `subagent_state_update {state: "completed"}` comes on the root before the parent's next tool call. Both are before the prompt's answer.
- **B4 background subagent (Claude).** The prompt answers before the child ends; the child's traffic and its `subagent_state_update` follow it. The follow-up is framed by an `autonomous-turn-…` task whose description names the handback ("This agent's report was delivered to you as a message from …").
- **B5 parallel (Claude).** Two `subagent_spawned`, each child on its own session with its own `parentToolUseId`. Since neither Agent call is reported, the link is the child's session id only.
- **B6 forked skill (Claude).**
  - Typed as `/tally`, it gives `subagent_spawned {name: "/tally", task: "Base directory for this skill: …"}`, whose children carry `parentToolUseId: "forked-command-tally"`, a made-up id. Nothing names a Skill call, and the turn's usage is all zeros.
  - Run through the Skill tool, the root gets a `tool_call` named `Skill` (`_meta.jetbrains.air.skill {name, path}`). The child's `parentToolUseId` is that Skill call's id, and the call ends with `_meta.claudeCode.toolResponse.status: "forked"`.
- **B7 load (Claude).**
  - The replay sends `subagent_spawned` with a made-up id `ROOT:replay-subagent:TOOLUSEID`, and the child's history (with its user message) on that id.
  - The child's `subagent_state_update {completed}` is replayed **at the end**, after the root's later calls, right before `loadReplayEnd`; it is not in the child's place.
  - The Agent call isn't replayed either.
- **B8 cancel (Claude).** `session/cancel` sent right after the answer, with the child running: the child gets `subagent_state_update {state: "cancelled"}`. The background `ping` keeps running, ends `completed`, and starts an autonomous turn. The first try of the background Agent call came back as a root `tool_call` with status `failed` and `_meta.claudeCode.nonExecutionKind: "automode-unavailable"`; it is the only Agent call ever reported, and Claude retried unreported.
- **B9 goal (Claude).**
  - `_session/goal` and `/goal` are advertised. The snapshot is `session_info_update._meta.jetbrains.air.goal {objective, status: "active", controlMethod}` only: **no `iterations` or `lastReason`**.
  - The goal was met in the first turn, and the snapshot stayed `active` until `clear`, which sends `goal: null`.
  - `pause` is `-32602` "goal action must be \"set\" or \"clear\"".
- **B10 background terminal (Codex).**
  - Asked by its shell's yield (a plain "background terminal" prompt got a detached `Start-Process`), Codex sends, after the turn's idle `threadStatus`, the `tool_call_update` marker `asyncTasks.backgrounded: true` and then `async_task_spawned {asyncTaskId: toolCallId, name: COMMAND, taskType: "shell", showInTranscript: false, canStop: true, toolCallId}`. **The marker comes before the spawn**, the reverse of Claude, and there is no `async_task_progress`.
  - Stop answers `{"stopped": true}`, then `async_task_state_update {state: "stopped"}` and the call's `tool_call_update {status: "failed", _meta.terminal_exit.exit_code: -1}`.
- **B11 subagent (Codex).** `subagent_spawned {subagentSessionId, name: "List files", task: "Delegated task for List files", capabilities: {}}`: `task` is a placeholder, and there is no `prompt`. Nothing links the child to a spawn call. The child's command is a `tool_call` on the child session, and `subagent_state_update {completed}` comes on the root.
- **B12 goal (Codex).**
  - Snapshots are `session_info_update._meta.jetbrains.air.goal {objective, status, tokenBudget, tokensUsed, timeUsedSeconds, createdAt, updatedAt, controlMethod}`.
  - `pause`, `resume` and `clear` each answer `{}` with a snapshot (`paused`, `active`, `null`). Resume runs a turn, which sends `complete`.
  - After that turn's idle, **an older `active` snapshot (earlier `updatedAt`) came again**, so a reader should order snapshots by `updatedAt`.
- **B13.** Copilot and Antigravity run `bash` and `suggestion` with this declaration as before, with no async-task or subagent updates.

## Risks / Trade-offs

- [The AIR doc is experimental, and the subagent draft may be dropped for the revised RFD] → the model is the RFD's (decision 2); a change of form is a decoder change behind `forms::Update`, pinned by captures of a named adapter version.
- [Declaring `nativeSubagentSessions` without routing drops child output] → declaration and routing land in one task (decision 1), and a reducer test over B3 checks the child's text arrives in its log.
- [A child can't be linked to its line] → it stays reachable from the dropdown; nothing is guessed (decision 4).
- [Many subagents use memory and checkpoint space] → the bounds of decision 4 keep four child logs of 624 KiB, within the checkpoint's 64 MiB; a dropped log says so.
- [The checkpoint's bound is left 100,223 bytes under the holder's 64 MiB] → any later state a checkpoint holds must cut something here or wait for a holder protocol that raises the limit (open question 8's Alternative B); the compile-time assert and the pinned figures fail the build first.
- [A subagent streams one command's output at a time, and keeps 16 KiB of plans] → its tool calls' content still arrives whole with each update; a plan left out says so.
- [Only four child logs of 624 KiB are kept, so a long or busy subagent's older entries, and a fifth running subagent's whole conversation, are gone] → the user's choice (open question 8, Alternative A) over not checkpointing the logs or a new holder protocol; the records stay, and a dropped log says so.
- [`backgroundSubagents` lets a prompt go while a child still runs] → that's the point; a child's permission request still reaches the person through the dropdown's attention and its own conversation.
- [No way in Brindle to stop a background subagent or the agent's own turn] → the user's choice (open question 5); a background command has its own stop, and the agent ends the rest.
- [A Claude subagent has no line in its parent's log, since Claude doesn't report the Agent call (B3)] → it is reachable from the dropdown, Next Subagent and its attention, as the user chose (open question 7); a line Brindle draws at the spawn is the follow-up `agents-subagent-spawn-line`.
- [A protocol 4 client of an older dev build can't read the new events] → the accepted risk of unreleased protocol 4 (decision 14).
- [Three unmerged changes edit one constant and claim numbers] → disjoint numbers, and the later lander renumbers (decision 14).

## Migration Plan

1. Capture requests B1–B13 ran on Windows (task 1.2, done 2026-12-11) and are folded into the decisions.
2. Task groups 2 to 6 build in order; G25 and G26 were approved and are built in group 6.
3. Nothing persisted outside the unreleased protocol, so a rollback is a revert.

## Open questions for the user

Each was decided as recommended while the user was away; the user answered 1–6 on 2026-12-13 and 7–8, raised since, on 2026-12-14, and each answer is recorded under its question.

1. **UX: the subagent line opens the child, not an inline nest.** The pinned AI Elements Subagent pattern nests the child's calls under its line. Your 2026-12-06 decision swaps the conversation instead, which this design keeps. *Recommended:* keep your decision (a subagent's conversation can be long; nesting it fills the main one). *Alternative:* the reference's nest, with the swap as a second action.
   - **Answered (2026-12-13):** as recommended; the line opens the child's conversation.
2. **UX, gap G25: the goal's line.** *Recommended:* a Plan-pattern line first in the plans area (`Goal: OBJECTIVE`, status and iterations, the last reason when open), controls in the palette. *Alternative:* the goal in the dropdown's menu as a third group, with no line.
   - **Answered (2026-12-13):** G25 approved: the Plan-pattern line first in the plans area, `Goal: OBJECTIVE` with its status, plus Codex's tokens and time when sent, and **no iterations or last reason** (the captures show neither agent sends them); controls in the palette. Decision 12 and the design-system table follow it; task 6.5 builds it.
3. **UX, gap G26: attention on a breadcrumb item.** *Recommended:* a destructive Badge `waiting` after the item that waits. *Alternative:* no mark on the trail; the dropdown's mark and trigger alone.
   - **Answered (2026-12-13):** G26 approved as recommended. Decision 9 follows it; task 6.6 builds it.
4. **UX: one dropdown for subagents and tasks** (decision 9). *Recommended:* one menu with two groups at the row's end. *Alternative:* subagents in the dropdown, tasks only on their own lines and in the palette.
   - **Answered (2026-12-13):** as recommended; one dropdown with two groups.
5. **UX: Stop All Background Work** sends a root cancel with no turn running (decision 8). *Recommended:* offer it. *Alternative:* no way to stop background subagents but the agent's own.
   - **Answered (2026-12-13), not the recommendation:** no Stop All Background Work action; per-task stops only. Decisions 7–9, the specs and tasks 3.5, 4.3, 5.2 and 6.3 drop it, and a cancel with no turn stays a no-op.
6. **The file-change report** (decision 1). *Recommended:* defer to `agents-air-file-changes` for its cost on every Claude turn. *Alternative:* declare it here and draw a "changed files" Marker at each turn's end.
   - **Answered (2026-12-13):** as recommended; deferred to `agents-air-file-changes`.
7. **UX, raised by the captures (2026-12-14): a Claude subagent has no line to open it from.** Claude never reports the Agent call on the root (B3, B5, B7), so the user's "the subagent's own tool line opens it" has no line to attach to for Claude; Codex links nothing either (B11). Under the design as it stands (decisions 4, 6), such a child is unlinked and reached from the dropdown and Next Subagent. *Recommended:* keep that for now, building the line for the calls that are linked (a Skill call's forked skill), and propose a Brindle-made subagent line in the parent's log at the spawn as a follow-up if the dropdown proves too far. *Alternative:* add that line here: an entry in the parent's log at `subagent_spawned`, drawn as the Subagent pattern's line, which needs a new entry kind and its wire form.
   - **Answered (2026-12-14):** as recommended. Unlinked subagents are reached from the dropdown and Next Subagent; a line is drawn only where a call is linked (a Skill call's forked skill). A Brindle-made spawn line is the proposal-only follow-up `agents-subagent-spawn-line`, with the captures' evidence (B3, B5, B7, B11). Decisions 4 and 6, the agent-zones spec's subagent line and task 5.3 follow it.
8. **Bounds, raised in implementation (task 1.5, 2026-12-14): decision 4's bounds don't fit the checkpoint or the trim.** `LARGEST_CHECKPOINT` is 60,384,193 bytes today, 6.4 MiB under H1's `MAX_CHECKPOINT_LEN` (64 MiB, the largest checkpoint either side accepts, shipped in v0.3.0's holders). Decision 4 adds, stored: child logs 8 × 2 MiB measured, up to 32 MiB as a stored log is twice its measure; 64 child records whose name, task and `Other` end are `FIELD_LIMIT` (64 KiB) each, escaped, about 24 MiB; 32 tasks of six `FIELD_LIMIT` strings, about 24 MiB; the goal and the ACP ids besides. And a child log's trim can't progress: its mark, `CHILD_LOG_TRIM_TO` (1.5 MiB), is below `LARGEST_ENTRY` (a 1 MiB text entry escaped, over 2 MiB), the main log's own condition (`LARGEST_ENTRY <= LOG_TRIM_TO`). *Recommended:* keep H1's 64 MiB; cut the record strings (a child's name 256 bytes and task 1 KiB; a task's id 1 KiB, name 256 bytes, description and summary 1 KiB each, output `MAX_PATH`; the goal's objective 4 KiB; an `Other` name 64 bytes), about 0.8 MiB in all; keep child logs in memory at 8 × 2 MiB with a child's text entry at 256 KiB (so its largest entry is under its 1.5 MiB mark), and checkpoint the records, tasks and goal but not the child logs: a core restart keeps each child's record with `log: Dropped`. *Alternative A:* checkpoint the child logs within the headroom, about 4 logs of 640 KiB. *Alternative B:* a new holder protocol that raises `MAX_CHECKPOINT_LEN` to 128 MiB.
   - **Answered (2026-12-14), not the recommendation:** Alternative A. The child logs are checkpointed within H1's headroom, four logs of 640 KiB, with `MAX_CHECKPOINT_LEN` kept at 64 MiB, and the record, task and goal strings are still cut as the recommendation listed. Worked out in task 1.5 (decision 4's bounds): `MAX_CHILD_LOGS` 4, `CHILD_LOG_LIMIT` 624 KiB (about 640, less each kept log's one open output and 16 KiB of plans), `CHILD_LOG_TRIM_TO` 468 KiB, a child's text entry at `CHILD_ENTRY_LIMIT` 128 KiB so its trim progresses, a log whose newest entry alone passes the mark dropped, `MAX_PLAN_FILES` 8, and `LARGEST_CHECKPOINT` 67,008,641 bytes. Children past the four logs, and logs past the bound, follow decision 4's dropping rules. Decisions 4, 7, 11 and 12, the agent-sessions spec's bounds and tasks 1.5, 3.3 and 3.6 follow it.
