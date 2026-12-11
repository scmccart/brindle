# Proposal

**Depends on:** `agents-air-extensions` (archived 2026-12-08, merged in #214: Brindle declares `_meta.jetbrains.air` to every agent, reads its display records through `remote-agent/src/acp/air.rs`, and mirrors `[agent] prompt_suggestions` into Codex's `CODEX_ACP_PROMPT_SUGGESTIONS`) and `agents-tool-steps` (archived 2026-12-11: step groups drawn as Chain of Thought, which Codex's commentary joins).
**Coordinates with:** `agents-clear-rename` (PR #238, open: Brindle's `/clear` and `/rename` win over Codex's own `rename`; this change's command actions are matched after zone commands and before option commands, so the two meet only in `src/agent/commands.rs`'s `local_command`, and whichever lands second rebases); `agents-air-background-work` and `agents-air-session-management`, which own the records both adapters send (see "Shared with the other AIR follow-ups"); `agents-acp-v2`, since codex-acp moves several of these to ACP v2's own forms; `agents-usage-codex`.
**Next:** nothing depends on it.

**Status: designed (2026-12-11).** Specs, design and tasks are written. Five facts wait on a real Codex run (design, "Capture requests"); the tasks that need them say so, and everything else is built on the 2.13.0 captures in `remote-agent/tests/fixtures/acp/` and codex-acp's AIR doc. Each open question in the design has a recommendation the tasks follow.

## Why

AIR is one namespace (`_meta.jetbrains.air`, version 1) that each adapter fills with its own records, and each documents its set. codex-acp's doc (https://github.com/agentclientprotocol/codex-acp/blob/main/docs/air-extensions.md, experimental, Apache-2.0) shares most records with claude-agent-acp's, so `agents-air-extensions` already gives Codex users compaction markers, the predicted prompt, Git-patch diffs, failure records, recommended options and mode kinds. Codex also sends records of its own, which Brindle ignores today.

The most visible gap is the message phase. Codex marks every agent message as running commentary or the final answer, and Brindle draws both alike: a Codex turn reads as narration ("I'll run the tests", "The tests pass; now the lint") around the tool lines, with the answer at the bottom looking no different.

## What Changes

- **Message phase.** An agent message keeps Codex's phase (`commentary` or `final_answer`, from `_meta.jetbrains.air.phase` on each `agent_message_chunk`). A change of phase starts a new message, so a commentary and the answer after it are never one entry. In the zone, a commentary message is a step of its turn's step group, drawn as one of Chain of Thought's trace lines (its text on one line, the whole text in the zone's sheet on a press), so it folds with the tool lines around it, and the final answer stands alone below the group. A commentary that ends its turn with no answer after it is drawn as an ordinary message, so no turn hides its last words. Messages with no phase (every other agent's) are unchanged.
- **Command actions.** An available command's `commandAction` of kind `setConfigOption` (Codex's `/plan`, which sets `collaboration_mode` to `plan`, with `default` as its reset value) is kept with the command. Brindle runs such a command as the option change it is, with no prompt: `/plan` turns plan mode on, and turns it off when it is already on. The slash list marks the command `On` while the option holds its value. `prefixPrompt` (Codex's `/goal`) is read and not kept: `/goal` stays a prompt, as today, and its state belongs to `agents-air-background-work`'s goal.
- **Streamed plans.** Brindle declares `planContentDelta`. Codex then sends a Markdown plan's later updates as appended text, and the server appends it to the plan it holds (one new transcript event, `plan_appended`), so a long plan isn't sent whole every 150 ms, to the core or to attached clients. A completed plan that differs still arrives whole.
- **Not declared:** `rawInputRendering` (Brindle draws a tool call's `content`, which the capability empties) and `codexHooks` (hook trust is kept in the user's Codex home for every project; a follow-up decides whether Brindle offers it, design Open Questions). `knownModels`, the elicitation `customAnswer` mark and a permission option's AIR description aren't read.
- **Client protocol 4 and its transcript are amended in place** (both unreleased): an optional `phase` on agent entries, an optional `sets` on slash commands, and the `plan_appended` event. No new client message: `/plan` is sent as `AGENT_SET_OPTION`.

## Shared with the other AIR follow-ups

Records both adapters send. Each is owned by the change named, which designs it for both adapters; this change builds none of them.

- **Goal** (`goal` in the `initialize` answer; `_session/goal` with `set`, `pause`, `resume`, `clear`; snapshots on `session_info_update`): `agents-air-background-work`. Codex's `/goal` command carries `prefixPrompt` with a state presentation, which that change can show from the goal snapshot.
- **Async tasks** (`asyncTasks`): Codex's are background terminal commands, with `showInTranscript: false` and `_session/async_task/stop`. ACP v2 replaces them with its own background snapshots. `agents-air-background-work`.
- **Agent file-change report** (`agentFileChangeReport`): `agents-air-background-work`.
- **Native subagent sessions** (`nativeSubagentSessions` or ACP's `clientCapabilities.subagents`): Codex's is a v1 bridge; without it a Codex subagent stays a tool call marked `subagent: true`. `agents-air-background-work`.
- **Session index, rename, archive, fork, rewind** (`sessionIndex`, `sessionRewind`, the `fork` record): the same requests, with Codex's own refusals (a rewind is refused while a prompt runs or background work would be killed, and never reverts files). `agents-air-session-management`.

## Inherited from `agents-air-extensions` (done)

- **The predicted prompt's off switch reaches Codex.** A written `[agent] prompt_suggestions` is mirrored into `CODEX_ACP_PROMPT_SUGGESTIONS` (`src/server/agent.rs`); an absent key leaves Codex its default.
- **Codex's predicted prompt** arrives only as `_meta.promptSuggestions` on `session_info_update`, cleared to `[]` when a prompt starts; the `_meta` form shows it, as that change decided.
- **Failure records from Codex** are read as Claude's. No Codex limit or rate-limit record has been captured yet (design, capture C5).
- **Compaction from Codex** carries no trigger, token counts or duration, and no summary chunks, so its marker reads `Conversation compacted`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-sessions`: the AIR declaration gains `planContentDelta`; an agent message keeps its phase, and a change of phase starts a new message; a Markdown plan grows by appended text; a slash command keeps the option it sets.
- `agent-zones`: commentary as a step of its turn's step group, its line and sheet, and as an ordinary message when nothing follows it; a command that sets an option runs as that option's change, turns it back when already set, and shows `On` in the slash list.
- `command-line`: the dump's agent entry line names its phase, and the commands line counts the commands that set an option.

## Impact

- **`brindle-transcript`:** `Entry::Agent.phase: Option<MessagePhase>`, `SlashCommand.sets: Option<SetsOption>`, `Event::PlanAppended { id, text }` and its fold; fixtures under `tests/fixtures/v4/`, fuzz cases and fold tests.
- **`brindle-remote-agent`:** `acp/air.rs` (`message_phase`, `command_action`, `plan_delta`), `acp/v1/encode.rs` (the declaration), `acp/v1/decode.rs` (the phase on a chunk, the action on a command, the delta on `plan_update`), `acp/forms.rs`, the reducer (`reduce/mod.rs`'s chunk runs, `reduce/plans.rs`), `acp/limits.rs`, the fake ACP agent's script, and reducer tests over the Codex AIR captures.
- **`brindle-ui`:** nothing new: the commentary line is a `TraceLine`, its sheet the relayed text's, and the `On` mark the prompt input suggestion's existing badge.
- **`brindle`:** `src/agent/model/steps.rs`, `src/agent/model/blocks.rs`, `src/agent/model/sheet.rs`, `src/agent/model/dump.rs`, `src/agent/commands.rs`, `src/agent/view.rs`; `docs/reference/debug-hooks.md`, `docs/code-map.md`, `docs/manual-checks/README.md`.
- **Captures:** the requests for a real Codex run in the design's "Capture requests", made by the brindle-windows session, never by a subagent.
- No new dependency, config key or client message.

## Licensing

codex-acp is Apache-2.0 (its LICENSE, copyright JetBrains) and the doc sets no terms of its own. Brindle implements the wire contract from its description. These artifacts paraphrase and link it, and never copy its text. Short identifiers (keys, enum values, method names) are used as the wire needs them.
