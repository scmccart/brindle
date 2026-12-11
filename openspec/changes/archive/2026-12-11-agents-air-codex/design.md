# Design

## Context

See proposal.md for why. This design rests on:

- **codex-acp's AIR doc** (https://github.com/agentclientprotocol/codex-acp/blob/main/docs/air-extensions.md, read 2026-12-11 from the main branch). What this change reads from it:
  - `agent_message_chunk._meta.jetbrains.air.phase` is Codex's message phase, sent to every AIR client with no capability. It replaces the old `_meta.codex.phase`, which no client gets any more.
  - An available command's `_meta.jetbrains.air.commandAction`: `/plan` is `{kind: "setConfigOption", configId, value, resetValue, presentation: "state"}`, and `/goal` is `{kind: "prefixPrompt", presentation: "state"}`. No capability.
  - `planContentDelta`: the first `plan_update` of a Markdown plan carries its whole text; each later one carries `plan.content: ""` and the appended text in `_meta.jetbrains.air.contentDelta`. Updates are throttled to one per 150 ms. When the completed plan differs from the streamed text, a whole snapshot follows. Without the capability every update is a whole snapshot.
  - `rawInputRendering`: readable input (a subagent's prompt, a reviewed action, an elicitation question) is no longer copied into `content`.
  - `codexHooks`: `_codex/hooks/list` and `_codex/hooks/trust`, with trust written to `hooks.state` in `$CODEX_HOME/config.toml` for every project using that home.
  - A plan review is a permission request (`toolCallId: plan-review:<id>`, `kind: switch_mode`, options `implement_plan` and `revise_plan`) with the plan in `rawInput.plan`, sent to every client.
- **The 2.13.0 captures** (`remote-agent/tests/fixtures/acp/codex-acp-2.13.0-air-{bash,compact,edit-write,options,suggestion}.log`, with today's declaration, and their `-old-` twins without it):
  - The `initialize` answer's `_meta.jetbrains.air.capabilities` lists `sessionFailure`, `diffPatch`, `agentFileChangeReport`, `customInstructions`, `nativeSubagentSessions`, `asyncTasks`, `recommendedValue`, `rawInputRendering`, `planContentDelta` and `codexHooks`, and a `goal` object.
  - Every `agent_message_chunk` carries a `messageId` and a phase, `commentary` or `final_answer`. All chunks of one `messageId` have one phase. In every captured turn a commentary message is followed by a tool call before the next message, so today's chunk runs never merged two messages in them; nothing on the wire prevents it.
  - The `-old-` runs carry no phase at all.
  - `/plan` carries `setConfigOption` naming `collaboration_mode`, `plan` and reset `default`; the session's config options include `collaboration_mode`, a select of `default` and `plan`. `/goal` carries `prefixPrompt`. Skills carry `skillPath` (already read).
  - No capture has plan mode, a `plan_update`, a load or resume with history, or a cancelled turn.
- **What Brindle does today** (`main` at `da2f1e37`):
  - `acp/v1/encode.rs` declares `["diffPatch","sessionFailure","recommendedValue","loadReplayEnd"]` (the `AIR` constant, its bytes pinned by a test).
  - `acp/v1/decode.rs`'s `chunk` reads a chunk through the schema crate's `ContentChunk` and keeps only its content (`Update::AgentChunk(Content)`). The reducer's chunk run (`reduce/mod.rs`, `Run { kind, entry }`) appends every agent chunk to the open agent entry until another kind of entry starts; it never reads a `messageId`.
  - `acp/v1/decode.rs`'s `plan_update` reads a Markdown plan's `content` whole into `PlanChange::Set`; `reduce/plans.rs` replaces the held plan and emits `Event::Plan` whole.
  - `src/agent/model/steps.rs` (`agents-tool-steps`) groups a turn's consecutive steps (tool call, thought, relayed text, permission request); an agent message cuts a run.
  - `src/agent/commands.rs`'s `local_command` turns a prompt into a zone command (`/exit`, and `/clear` and `/rename` once `agents-clear-rename` lands) or an option command (`Local::Set`), else it is sent as text. `/plan` is sent to Codex as the prompt `/plan` today.
  - A relayed text is a one-line marker that opens its whole text in the zone's sheet (`ZoneSheet::Relayed`, G18).
- **Client protocol 4 and the transcript are unreleased** (`v0.3.0` predates them; `transcript/src/lib.rs`: the `agents-*` changes amend them in place).

## Goals / Non-Goals

**Goals:**
- Tell Codex's commentary from its answer in the zone, folding the commentary into the step group it narrates, without hiding a turn's last words.
- Run Codex's `/plan` as the option change it is, with no prompt turn.
- Stop re-sending a streamed Markdown plan whole on every update.
- Every decision a pure function or GPUI-free model with unit tests; the reducer stays pure (`fcis R1`–`R3`).

**Non-Goals:**
- The records shared with Claude's adapter (goal, async tasks, file-change report, native subagents, session index, rename, archive, fork, rewind): `agents-air-background-work` and `agents-air-session-management`.
- `rawInputRendering`, `codexHooks`, `knownModels`, the elicitation `customAnswer` mark, and a permission option's `_meta.jetbrains.air.permission.description` (decision 1).
- `prefixPrompt`: `/goal` stays a prompt; its on or off state is the goal snapshot's, which `agents-air-background-work` reads.
- Splitting agent messages on `messageId`. That would change every agent's messages (Claude's and Copilot's too) and is its own question; the phase split (decision 3) is what Codex's display needs.
- ACP v2's forms (`agents-acp-v2`); `acp/air.rs` stays version-neutral so v2's decoder can call the same readers.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `MessagePhase`, `Entry::Agent.phase`, `SetsOption`, `SlashCommand.sets`, `Event::PlanAppended`; fold, encodings, fuzz | pure | `brindle-transcript` (`event.rs`, `fold.rs`, `fuzz.rs`) |
| Reading `phase`, `commandAction` and `contentDelta` from a `_meta` value | pure, whole module | `brindle-remote-agent`, `acp/air.rs` |
| The declaration; each message's `_meta` handed to `acp/air.rs` | decoder and encoder | `acp/v1/encode.rs`, `acp/v1/decode.rs` |
| `Update::AgentChunk { content, phase }`, `PlanChange::Append`, `forms::SlashCommand.sets` | forms | `acp/forms.rs` |
| A phase change starting an entry; appending plan text; keeping a command's option | pure (the reducer) | `acp/reduce/mod.rs` (`chunk`, `text_run`, `cite`), `acp/reduce/plans.rs`, the commands' bounding in `acp/reduce/` |
| Bounds for the new fields and event | pure | `acp/limits.rs` |
| Whether a commentary is a step; its line; its sheet | pure, GPUI-free model | `brindle`: `src/agent/model/steps.rs`, `src/agent/model/blocks.rs`, `src/agent/model/sheet.rs` |
| `/plan` as an option change; its `On` state | pure | `src/agent/commands.rs` |
| The dump | pure | `src/agent/model/dump.rs`, `src/agent/commands.rs` (`Completion::lines`) |
| Drawing the line, opening the sheet, the badge | shell | `src/agent/view.rs` |

No crate reference changes (`ports R1`–`R3`). `acp/air.rs` names no ACP version (`ports R14`) and is already in `fcis`'s whole pure modules table and `PURE_MODULES`. No platform code (`ports R4`, `R5`).

## Decisions

### 1. What Brindle declares

The AIR capabilities become `["diffPatch","sessionFailure","recommendedValue","loadReplayEnd","planContentDelta"]`, still one hand-written constant in `acp/v1/encode.rs` with its bytes pinned. The declaration still doesn't depend on the profile or the agent. Claude's adapter doesn't document `planContentDelta`, and ignores a capability it doesn't know, as its doc requires of a malformed or unknown declaration; if it ever streams plans this way, the same reader serves it.

The declaration and the reader of appended text land in one task (task 2.4): declaring it without the reader would read every later update's empty `content` as a plan emptied.

Not declared, and why:
- `rawInputRendering`: Brindle draws a tool call's `content` and shows `rawInput` only in the raw sheet of a call with no content. Declaring it would empty a Codex subagent's prompt and a reviewed action's text from the tool rows (`agents-air-extensions` decision 1 made the same call for Claude).
- `codexHooks`: open question 1.
- `knownModels`, `customAnswer` and a permission option's description need no declaration and have no place in Brindle today: Brindle offers no provider gateway, no form elicitation, and draws a permission option as its name alone.

*Rejected:* not declaring `planContentDelta` and keeping whole snapshots. A 64 KiB plan streamed at one update per 150 ms is up to about 430 KiB a second to the core and again to every attached client, each copy replacing the last, for text that only grew.

### 2. Reading the phase

`acp/air.rs` gains `message_phase(meta) -> AirRecord<MessagePhase>`: `Read(Commentary)` for `"commentary"`, `Read(FinalAnswer)` for `"final_answer"`, `Unread { Malformed }` for any other value or a value that isn't a string, `Absent` without the key. It follows the module's rules (`agents-air-extensions` decision 3): namespace version 1 only, unknown keys ignored, no panic, and the existing property test feeds it arbitrary JSON.

`acp/v1/decode.rs`'s `chunk` takes the chunk's `_meta` out of the raw value before the schema crate reads the rest, and returns `forms::Update::AgentChunk { content, phase: Option<MessagePhase> }`, `None` for `Absent` and `Unread` (`railway R5`: an unknown phase costs nothing but the phase). User and thought chunks don't read it: the doc puts the phase on agent messages only.

`MessagePhase` is a closed enum in `brindle-transcript`, `Commentary | FinalAnswer`:
- *Rejected:* a catch-all `Other { name }`. Nothing Brindle draws or dumps would use an unknown phase's name, so it would be a field without a meaning Brindle uses (`types R12`); an unknown phase reads as none.
- *Rejected:* a `commentary: bool`. `FinalAnswer` is what the agent said, the dump shows it, and the step rule (decision 4) treats it apart from commentary while treating it as no phase, which a bool would blur.

### 3. A change of phase starts a new entry

`Entry::Agent` gains `phase: Option<MessagePhase>`, omitted when unset, set from the chunk that adds the entry. In the reducer, an agent chunk continues the open run's entry only when its phase equals that entry's phase (both `None` included); otherwise the run ends and the chunk adds a new entry. The phase is read from the entry in the log (`self.s.transcript`), so `Run` and the checkpoint gain nothing. A citation chunk (`resource_link`, `cite`) follows the same rule, so a link sent with the answer never lands in the commentary before it.

`Event::Appended` never changes a phase: an entry's phase is fixed at its `Added`.

*Rejected:* ending the run on every `messageId` change. It is the more general rule, but changes every agent's messages and the existing reducer tests over Claude's and Copilot's captures, for no visible gain here (Non-Goals).

### 4. Commentary in step groups

`src/agent/model/steps.rs` gives a commentary entry the role `Step { drawn: true, pending: false }` when `commentary_is_step(entries, id, live)` says so, else `Cut` as today. The pure rule:
- while its turn works (`live` is `Working` or `Stopping` and nothing but steps and skipped entries follows it), it is a step;
- once its turn is over, it is a step only when a later agent entry of its turn has another phase or none (the answer came);
- otherwise (a turn stopped, failed or ended on commentary) it is `Cut`, and drawn as an agent message.

The turn boundary is the next user entry, as `step_runs` already finds it. At a turn's end the last commentary can flip from step to message; the splice goes through the same path as a group opening or closing, which keeps the rows in view still (`agents-tool-steps` decision 2).

A commentary step counts in the summary's `Took N steps`, as a thought does: it is a line of the group.

**Its line.** `BlockBody::Commentary { line }`, its inset on the `Block` as every step's is: a `TraceLine` with lucide `message-square` as its icon and the commentary's text on one line (each run of line breaks a space, `blocks::relayed_line`'s rule), the title cut at the line's end by `TraceLine`'s truncation, no status, and the `chevron-right` a line that opens a sheet shows. A press opens `ZoneSheet::Commentary { entry }`, which draws the whole text as the relayed text's sheet does: plain text, titled `Commentary`. A commentary that is `Cut` draws as any agent message (`BlockBody::AgentPart`).

*Rejected (recommended alternatives in open question 2):*
- drawing commentary as a muted agent message outside the groups: every Codex turn would still read as narration between groups, the reverse of what the user asked for;
- folding commentary into a collapsible of its own once the answer arrives: a second fold beside the step group's, which already folds what the commentary narrates;
- a `ChainOfThoughtStep` holding the whole wrapped text: the pinned Chain of Thought draws each step as a `TraceLine` with a truncating `TraceTitle`, and has no step that holds text, so it would be a gap;
- hiding commentary by `[agent] transcript` level: the levels weigh notices only, and messages are drawn at every level (`agents-transcript-verbosity`).

### 5. A command that sets an option

**Kept.** `acp/air.rs` gains `command_action(meta) -> AirRecord<CommandAction>`, where `CommandAction` (in `acp/air.rs`) is `SetOption { config, value, reset: Option<String> }` or `PrefixPrompt`, and any other `kind` is `Unread`. `presentation` is read and not kept: Brindle shows the `On` state whenever the option holds the value (below). The decoder puts a `SetOption` on `forms::SlashCommand.sets`; a `PrefixPrompt`, an `Unread` or an absent record leaves it `None`. The reducer bounds it with the command: the config id and each value within the bounds `reduce/options.rs` keeps an option's id and its choices' values within (`MAX_OPTION_ID` and its rows in `acp/limits.rs`), an action past them left out, as an unreadable record is. `brindle-transcript`'s `SlashCommand` gains `sets: Option<SetsOption { option: String, value: String, reset: Option<String> }>`, omitted when unset.

*Rejected:* keeping `PrefixPrompt` too. Brindle does nothing with it until a goal is shown, so it would be a field without a meaning Brindle uses (`types R12`); `agents-air-background-work` adds it with the goal.

**Run.** `commands::local_command(text, options, agent)` gains one arm, after zone commands and before option commands. An agent command alone on its line whose `sets` names an option the session has, a select whose choices hold `value` (and `reset`, when given):
- with nothing after it: `Local::Set { option, name, value }`, the value being `reset` when the option's current value is `value` and a `reset` is given, else `value`;
- with text after it: `Local::TakesNothing { name }`, kept in the input with `/NAME takes nothing after it`. `Local::TakesNothing` names the command by its typed name instead of its `ZoneCommand`, so zone commands and these share it.

Any other agent command is sent as text, as today. Precedence: zone commands (`/exit`, `/clear`, `/rename`) first, so Brindle's own still win; then these; then option commands, which already yield to an agent command of the same name. A `Local::Set` is sent as `AGENT_SET_OPTION`, as an option command's is, and is carried out while a turn runs.

**Shown.** `commands::Suggestion` gains `on: bool`, true for a command whose `sets` is valid as above and whose option's current value is `value`. `src/agent/view.rs` maps it to the prompt input suggestion's existing `badge` slot reading `On` (open question 3). `Completion::lines` ends that row with `  (On)`, as a Brindle command's ends with `  (Brindle)`. The dump's `--- commands` line gains ` sets=N`, counting the valid ones.

*Rejected:* sending `/plan` as a prompt, as today. Capture C2 shows Codex 2.13.0 takes the prompt `/plan` as the mode change (a `config_option_update`, then `end_turn` with no message and no usage), but as a prompt it adds a user entry with no answer, waits behind a running turn in the queue, and isn't documented for an AIR client; the option change it stands for is one request Brindle already makes for `/collaboration-mode plan`, and goes at once while a turn runs. *Rejected:* `/plan` always setting `value`, never `reset`: the doc presents it as a state, and AIR's chip turns it off the same way; without a reset the user would need `/collaboration-mode default`.

### 6. Appended plan text

**Read.** `acp/air.rs` gains `plan_delta(meta) -> AirRecord<String>`. `acp/v1/decode.rs`'s `plan_update`, for a Markdown plan:
- `Read(text)` → `PlanChange::Append { id, text }`, the update's own `content` ignored (it is `""`);
- `Unread` → `PlanChange::Unreadable { what: "its appended text" }`, never a `Set` of the empty `content`;
- `Absent` → `PlanChange::Set`, as today.

**Applied** (`reduce/plans.rs`, `agent_appended(id, text)`), the text cleaned as plan text is:
- the session holds a Markdown plan `id`: the text is appended as it came, with no separator added (capture C1: the first snapshot and the deltas concatenated equal the review's `rawInput.plan` byte for byte, and no closing snapshot follows), up to `PLAN_TEXT`; the rest is dropped and the plan marked `cut`, and appends after a `cut` add nothing. The kept text is emitted as `Event::PlanAppended { id, text, cut }`, in `TEXT_CHUNK` pieces as `Appended` is, so each event stays within `MAX_EVENT`. When the append would bring the session's plans over `PLANS_LIMIT`, it isn't kept, and the "at their limit" notice is said once, as for a whole plan;
- a client dismissed Markdown plan `id` (`AgentSession::dismissed`): the text is appended to the dismissed record, which now differs from what was dismissed, so the plan comes back whole as `Event::Plan`, as a changed whole plan does today (`agents-plans` decision 11);
- otherwise (no such plan, or a checklist): nothing is kept, and one warning notice says the agent sent plan text Brindle couldn't place, once per plan id until a whole plan of that id is kept or removed (`AgentSession::unplaced`, at most `MAX_UNPLACED_PLANS` ids, not checkpointed), so a plan streamed in deltas every 150 ms doesn't flood the log. The next whole snapshot is kept as any plan is. Not during a muted replay.

`Event::PlanAppended` folds by appending to the Markdown plan with that id and setting `cut` when it says so; the fold refuses it for a plan it doesn't hold or a checklist, with a `FoldError`, never a panic. A replay and a page send plans whole (`Event::Plan`), so `PlanAppended` is only ever live. The checkpoint keeps plans whole, as today.

*Rejected:* applying the append in the reducer but emitting `Event::Plan` whole: it saves the agent's pipe and not the clients', which a remote session's network carries.

### 7. Wire and state (`process R4`–`R6`, `R15`; `R1`–`R3`, `R12`)

Client protocol 4 and its transcript are unreleased, and this change amends them in place, as the agent series does (`transcript/src/lib.rs`):
- optional `phase` on `Entry::Agent` (`"commentary"` or `"final_answer"`), omitted when unset;
- optional `sets` on a slash command, omitted when unset;
- one event, `plan_appended { id, text, cut }` (`cut` omitted when false).

Each gets a fixture written once under `transcript/tests/fixtures/v4/` (`added-agent-phase.json`, `commands-sets.json`, `plan-appended.json`), a fuzz case, and encode, decode and fold tests. Existing fixtures stay byte for byte, since every new field is omitted when unset. No client message and no negotiation change: `/plan` uses `AGENT_SET_OPTION`, and Brindle and its core are always the same build (per-build copies). `acp/limits.rs` gains rows: an agent entry's `Added` with its phase, a command's `sets` (within the command list's derivation), and `PlanAppended` within `MAX_EVENT`.

The ACP side is read leniently: an AIR namespace or record of another version, or an unknown phase or action kind, is ignored, and the message read as without it.

- **A core restart** restores entries with their phase, the commands with their `sets`, and plans whole from the checkpoint. A chunk run open at the restart is re-derived from the log's last entry as today, and its phase is read from that entry. A plan streamed across the restart keeps growing from the text the checkpoint held; if the core missed appends while it was down, the agent's completed snapshot (sent when the completed plan differs from the stream) repairs it.
- **A Brindle crash** re-attaches and gets all of it in the page.
- **An upgrade** moves the log as today. An unreleased checkpoint format has no older reader to keep.

### 8. ACP v2 (`agents-acp-v2`)

codex-acp's doc lists the phase, command actions and plan deltas for its v1 surface. `message_phase`, `command_action` and `plan_delta` take a `_meta` value and name no version, so a v2 decoder calls them where v2 carries the same keys, and maps v2's own forms onto `Entry::Agent.phase`, `SlashCommand.sets` and `PlanChange::Append` where it has them. Nothing here is gated on the version.

## Design system

Reference URLs are at the pinned commit (`ui/README.md`, "Reference"); "follows" means no difference.

| Part | Follows | Difference | Kind |
| --- | --- | --- | --- |
| Commentary as a step | Chain of Thought (https://ui.shadcn.com/docs/ai-elements/radix/chain-of-thought): each step a `TraceLine` inside the summary's `TraceCollapsibleContent` | split one inset per scroller item | constraint already listed (`agents-tool-steps`: virtualized `MessageScroller` items can't share a parent) |
| Commentary line | Trace's `TraceLine` with `TraceIcon` and a truncating `TraceTitle` (https://ui.shadcn.com/docs/components/radix/trace); lucide `message-square`, the owner's icon; `chevron-right` as a tool line that opens a sheet (Tool, https://ui.shadcn.com/docs/ai-elements/radix/tool) | — | follows |
| Commentary's whole text | Sheet (https://ui.shadcn.com/docs/components/radix/sheet), as the relayed text's sheet: plain text, titled `Commentary` | over the zone, not the window | approved (G15, G18) |
| Commentary ending its turn | Message (https://ui.shadcn.com/docs/ai-elements/radix/message), as any agent message | — | follows (unchanged part) |
| Final answer | Message, as any agent message | — | follows (unchanged part) |
| `/plan`'s `On` | the prompt input suggestion row's badge (`Suggestion::badge`, a muted outline Badge, https://ui.shadcn.com/docs/components/radix/badge), an approved Brindle addition (`agents-exit-command`) | the addition used for a second word, `On`, beside `Brindle` | approved addition, new use for the user to confirm (open question 3) |
| A streamed plan | the plan above the prompt input, as today | — | follows (unchanged part) |

No new component and no new Brindle addition.

## Capture requests

Made by the brindle-windows session against codex-acp 2.13.0 or later with `scripts/capture-air.py`, with this change's declaration (the current one plus `planContentDelta`) and, where noted, `-old-` with today's. Each log goes to `remote-agent/tests/fixtures/acp/codex-acp-<version>-air-<name>.log`, its user paths and account scrubbed as the existing ones are. No subagent runs a real agent.

- **C1 `plan-stream`** (tasks 2.4 and 2.5). `session/new`; `session/set_config_option` `collaboration_mode` = `plan`; prompt "Plan, in at least eight numbered steps with a sentence each, how to add a `--verbose` flag to a small CLI. Don't change any file." Record every `plan_update` (its `planId`, `content` length, and `_meta.jetbrains.air.contentDelta` length), the order of the first full report, the deltas and any closing snapshot, and the plan review's `session/request_permission` (`toolCallId`, `kind`, options, `rawInput.plan`'s length); answer it `revise_plan`, then end. Also run it `-old-` (without `planContentDelta`) so the reducer test can check that both give the same final plan text. Needed: that deltas append exactly (no separator added or dropped), whether a closing snapshot arrives when nothing differs, and what the review looks like in Brindle's permission row.
- **C2 `plan-command`** (task 4.2). `session/new`; send `session/set_config_option` `collaboration_mode` = `plan`, then = `default`, recording each answer and any `config_option_update` and `available_commands_update` after it. Then, in a second session, send the prompt text `/plan` and record what Codex does with it for an AIR client (a mode change, a turn, or an error). Needed: that the option change alone turns plan mode on and off, and whether the command list changes with the mode (a state Brindle reads from the option, not from the list).
- **C3 `load-phases`** (task 2.2). Run the `bash` scenario, end the agent, start a new one and `session/load` that conversation (Codex advertises `loadSession`); then `session/resume` it in a third. Record whether replayed `agent_message_chunk`s carry the phase, and their `messageId`s. Needed: whether a continued Codex conversation keeps its commentary steps. If replays carry no phase, its messages read as ordinary messages, as today, and the risk below stands.
- **C4 `cancel-commentary`** (task 5.1). Prompt "Run `ping -n 30 127.0.0.1` and tell me the result." and send `session/cancel` once the first commentary has streamed and the command's tool call is in progress. Record the chunks, the tool call's last status and the stop reason. Needed: what a stopped Codex turn ends on, for decision 4's rule that its last commentary is drawn as a message.
- **C5 `limit`** (optional; only if the account is at a limit). Any prompt; record the `sessionFailure` records and the answer. Inherited from `agents-air-extensions`, whose reader follows the doc's shape; confirms Codex's mapping of its conditions onto the shared categories.

Captured 2026-12-11 on Windows against codex-acp 2.13.0 (ChatGPT login) by `scripts/capture-air.py --name codex-acp --plan-delta` (`--old-air` for the `-old-` twin), in throwaway directories, scrubbed as the others (`codex-acp-2.13.0-air-{plan-stream,old-plan-stream,plan-command,load-phases,load-phases-load,load-phases-resume,cancel-commentary}.log`):

| Request | Finding |
| --- | --- |
| C1 `plan-stream` | With `planContentDelta`: 7 `plan_update`s of one `planId`, the first a full `content` (916 chars), then 6 with `content: ""` and `_meta.jetbrains.air.contentDelta` (33–68 chars). The deltas append exactly: first + deltas equals the review's `rawInput.plan` byte for byte (1179). No closing snapshot arrived (nothing differed). `-old-`: 17 whole snapshots, growing, the last equal to the review's plan (1235). |
| C1, the review | One `session/request_permission` after the last `plan_update`: `toolCallId` `plan-review:<planId>`, `kind` `switch_mode`, title "Implement this plan?", options `implement_plan` (`allow_once`, "Yes, implement this plan") and `revise_plan` (`reject_once`, "No, and tell Codex what to do differently"), `rawInput` `{plan}` only. Answered `revise_plan`, the turn ended `end_turn`. |
| C2 `plan-command` | `session/set_config_option` `collaboration_mode` = `plan`, then `default`: each answer's `configOptions` and a `config_option_update` show the new `currentValue`; `mode` stays `agent`. No `available_commands_update` follows either change: the command list doesn't change with the mode. `/plan` as a prompt in a second session turns plan mode on (a `config_option_update` with `collaboration_mode` `plan`) and answers `end_turn` with `usage: null`: no turn, no message. |
| C3 `load-phases` | Live: a commentary message (14 chunks) and a `final_answer` (13), each one `messageId`. `session/load` in a new agent replays them as one chunk each, with the same `messageId`s and phases kept, after a `user_message_chunk`. `session/resume` in a third replays nothing (only `session_info_update`, `usage_update`, `available_commands_update`). |
| C4 `cancel-commentary` | `session/cancel` after 11 commentary chunks with the `ping` tool call in progress: the answer is `stopReason: "cancelled"`; the turn's only message is the commentary (no `final_answer`); the exec tool call and a `guardian_assessment:` tool call end `failed`. |
| C5 `limit` | Not captured: the account wasn't at a limit. |

The tests consume C1 to C4 as captured (C5 none): the readers and the reducer replay them, and the zone's real-core tests send their lines through a real core. What they changed here: decision 5's rejection of the prompt `/plan` now rests on C2's finding; decision 6 appends with no separator (C1); the C3 risk is resolved.

## Risks / Trade-offs

- [A replayed Codex conversation may carry no phase (C3)] → resolved by C3: `session/load` replays each message as one chunk with its `messageId` and phase, so a loaded conversation keeps its commentary steps (a reducer test replays it); `session/resume` replays nothing, so there is nothing to fold.
- [A commentary flips from step to message when its turn ends without an answer] → the splice keeps rows in view; the alternative, a turn's last words hidden in a closed group, is worse.
- [Truncated commentary hides some of the narration on the line] → the whole text is one press away in the sheet, and the group's summary still counts it; open question 2 offers the wrapped alternative.
- [A missed append (a core restart mid-stream, or an append Brindle couldn't place) leaves a plan short] → the agent's completed snapshot repairs it when the completed plan differs; until then the plan shows the text held, never a wrong one.
- [Declaring `planContentDelta` changes Codex's plan traffic for every Brindle user] → declaration and reader land together (task 2.4), C1 pins the shape, and a reducer test replays C1 against its `-old-` twin.
- [`/plan` run as an option change may differ from what Codex does with the prompt `/plan`] → C2 records both; the option change is the doc's own description of the action.
- [`codexHooks` not declared: a project's startup hooks may not run] → Codex runs only trusted hooks; a user trusts them with the Codex CLI as today (open question 1).
- [The doc is experimental] → every record is versioned and read leniently, falls back to the standard form, and is pinned by named-version captures.

## Migration Plan

1. The open questions below each have a recommendation; the tasks follow them. An answer that differs changes only the task it names.
2. Task groups 1 to 6 build in order. Tasks 2.2, 2.4, 2.5, 4.2 and 5.1 consume captures C3, C1, C1, C2 and C4; each says what it does until its capture exists.
3. `agents-clear-rename` (PR #238) and this change both edit `local_command`; whichever lands second rebases on the other.
4. Nothing persisted outside the unreleased protocol, so a rollback is a revert.

## Open Questions

Each has a recommendation, which the tasks follow until the user answers.

1. **Hook trust (`codexHooks`).** Trust is written to the user's Codex home for every project, and a Brindle prompt to trust a hook would change what the Codex CLI runs elsewhere. *Recommended:* leave it out of this change and record a proposal-only follow-up (`agents-codex-hooks`) that decides whether Brindle lists a project's untrusted hooks before a session opens; a user trusts hooks with the Codex CLI meanwhile. *Alternative:* declare it here and show the hooks list in the zone's starting state.
2. **How commentary shows.** *Recommended:* as decision 4: a step line in the turn's step group (one line, whole text in the sheet), a message when its turn ends on it. *Alternatives:* the whole text wrapped inside the group (a gap: the pinned Chain of Thought has no step holding text); a muted message outside the groups; no change.
3. **`/plan`'s `On` in the slash list.** It reuses the approved `Suggestion::badge` for a second word. *Recommended:* the badge reading `On`, shown only while on. *Alternatives:* no state in the list (the mode's footer button already shows the collaboration mode); `On` and `Off` both shown. *Status:* built as recommended (`Suggestion.on` mapped to the badge in `src/agent/view.rs`, `  (On)` in `Completion::lines`); it awaits the user's answer before the PR merges (`design R3`). If the answer is no, drop the badge mapping and the `(On)` mark; `Suggestion.on` and the dump's `sets=` stay.
