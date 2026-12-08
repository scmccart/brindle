# Proposal

**Depends on:** `agents-air-extensions` (Brindle declares `_meta.jetbrains.air` to every agent and reads its display records).
**Coordinates with:** `agents-air-background-work` and `agents-air-session-management`, which were written from claude-agent-acp's AIR doc and should take codex-acp's into account (see "Shared with the other AIR follow-ups"); `agents-acp-v2`, since codex-acp moves several of these to ACP v2's own forms; `agents-usage-codex`.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-08).** It came from `agents-air-extensions`' captures of other agents with the AIR declaration (that change's design, "The other agents with this declaration"): codex-acp 2.13.0 implements AIR too, contrary to the assumption that only claude-agent-acp did. It has no design, specs or tasks yet.

## Why

AIR is one namespace (`_meta.jetbrains.air`, version 1) that each adapter fills with its own set of records, and each documents its set. codex-acp's doc (https://github.com/agentclientprotocol/codex-acp/blob/main/docs/air-extensions.md, experimental, Apache-2.0) shares most records with claude-agent-acp's, so `agents-air-extensions` already gives Codex users compaction markers, the predicted prompt, Git-patch diffs, failure records, recommended options and mode kinds. It also has records of Codex's own, and Codex-specific behaviour behind the shared ones. Brindle reads none of these today and ignores them, as ACP asks.

The most visible gap is the message phase: Codex marks every agent message chunk as running commentary or the final answer, and Brindle draws both alike.

## What Changes (to design)

Codex's own records, in the order of their value to a person reading the zone:

- **Message phase** (`phase` on `agent_message_chunk`, no capability, for example `commentary` and `final_answer`): tell Codex's narration between tool calls from its answer, for example by drawing commentary muted or folding it once the final answer arrives, and letting verbosity weigh it. Codex also sends a plan as `final_answer` text to an AIR client that doesn't show plans; Brindle shows plans, so that case shouldn't arise.
- **Command actions** (`commandAction` on an available command, no capability): `/plan` is `setConfigOption` (a config id, a value and a reset value, presented as a state), and `/goal` is `prefixPrompt` (presented as a state). Brindle could run `/plan` as the option change it is, and show a state command as on or off in the slash list.
- **Plan streaming** (`planContentDelta`): later `plan_update`s carry only appended text in `contentDelta`. Today every update is a full snapshot; the capability saves the repeated text of a long plan, and needs the reducer to append, with a snapshot when the completed plan differs.
- **Rendering raw input** (`rawInputRendering`): with it, Codex stops copying readable input (a subagent's prompt, a reviewed action, an elicitation question) into `content`, and the client shows `rawInput`. Brindle declares neither this nor shows `rawInput` beyond its raw sheet, so it stays undeclared unless Brindle draws that input itself.
- **Hook trust** (`codexHooks`, `_codex/hooks/list` and `_codex/hooks/trust`): Codex's startup hooks, reviewed and trusted before a session opens. Trust is kept in the user's Codex home for every project. Whether Brindle offers this at all is open.
- **Known models** (`knownModels`, `_providers/models` without a session) and the elicitation `customAnswer` mark: small, listed for completeness.

## Shared with the other AIR follow-ups

Records both adapters send, with what Codex's doc adds:

- **Goal** (`goal`, advertised in the `initialize` answer; `_session/goal` with `set`, `pause`, `resume`, `clear`; snapshots on `session_info_update`): the same as Claude's, owned by `agents-air-background-work`, which should name both docs.
- **Async tasks** (`asyncTasks`): Codex's are background terminal commands, with `showInTranscript: false` because the command's own tool card keeps the output, and `_session/async_task/stop`. ACP v2 replaces them with its own background snapshots. Owned by `agents-air-background-work`.
- **Agent file-change report** (`agentFileChangeReport`, a report request on `session/prompt`): the same extension. Owned by `agents-air-background-work`.
- **Native subagent sessions** (`nativeSubagentSessions` or ACP's `clientCapabilities.subagents`): Codex's is a v1 bridge; without it a Codex subagent stays a tool call marked `subagent: true`. Owned by `agents-air-background-work`, whose decided presentation (a child replaces the conversation, with a breadcrumb) should work for both.
- **Session index, rename, archive, fork, rewind** (`sessionIndex`, `sessionRewind`, the `fork` record): the same requests, with Codex's own refusals (a rewind is refused while a prompt runs or background work would be killed, and never reverts files). Owned by `agents-air-session-management`.

## Inherited from `agents-air-extensions`

- **The predicted prompt's off switch doesn't reach Codex.** `agents-air-extensions` turns predictions off with `_meta.claudeCode.options.promptSuggestions: false`, which only Claude reads. Codex turns them off with the environment variable `CODEX_ACP_PROMPT_SUGGESTIONS=false` at its start. With `[agent] prompt_suggestions = false`, Brindle already shows no prediction from Codex, but Codex still spends one model call per turn making it. Setting that variable when the setting is off could move into `agents-air-extensions` itself, or come here.
- **Failure records from Codex.** Codex maps its own conditions onto the shared categories and actions (a retrying warning revised to an error when it gives up, `unauthorized` left to ACP's `authRequired`). `agents-air-extensions` reads them as Claude's; a Codex limit or rate-limit capture would confirm it.
- **Compaction from Codex** carries no trigger, token counts or duration, so its marker reads only `Conversation compacted`, and it sends no summary chunks.

## Open questions

- How a commentary message shows: muted, folded once the answer arrives, or only weighed by verbosity (`agents-transcript-verbosity`).
- Whether Brindle declares `planContentDelta` and `rawInputRendering`, which change what Codex sends rather than add to it.
- Whether hook trust belongs in Brindle, given that trust is shared by every project using the same Codex home.
- Which of these wait for ACP v2's own forms (`agents-acp-v2`), as codex-acp already moves subagents and background work there.
- What a protocol 4 client gets for each new form, and which client protocol version carries it (`process R4`–`R6`).

## Licensing

codex-acp is Apache-2.0 (its LICENSE, copyright JetBrains) and the doc sets no terms of its own. Brindle implements the wire contract from its description. Specs paraphrase and link it, and never copy its text.
