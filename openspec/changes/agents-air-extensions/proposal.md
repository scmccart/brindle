# Proposal

**Depends on:** `agents-ui-reference-gaps` (its `SessionOption.default` field and `OptionDefault`, the zone's `ZoneSheet`, and the permission request in its tool call's place, which this change's option, compaction and permission parts build on). Nothing archived beyond the agent series it amends.
**Coordinates with:** `agents-transcript-verbosity` (both amend the unreleased client protocol 4 in place; a failure record is not a notice, so its weights don't apply to it), `agents-acp-v2` (claude-agent-acp's v2 core serves only some of these extensions, and v2's own forms carry the rest), `agents-air-session-management` and `agents-air-background-work` (the other AIR groups, proposal only; this change declares AIR for both and implements none of theirs).
**Next:** `agents-air-session-management` and `agents-air-background-work` depend on it.

**Decided (user, 2026-12-06):**

1. The terminal server, as the ACP client, **always** declares `initialize.clientCapabilities._meta.jetbrains.air` with `version: 1` and only the capabilities it implements. It is not a profile setting. An agent that doesn't know AIR ignores the key.
2. **Scope is the display group only:** recommended config values and the per-model reasoning efforts, permission presentation, diff patches, session failure records, context compaction (ACP's `session.compaction` and the AIR record on it), the end of a load's replay, the predicted follow-up prompt, and the presentation hints (mode kind, command title, MCP and skill markers). Rewind, fork and the session index are `agents-air-session-management`'s; async tasks, subagents, the plan file, the file-change report and the goal are `agents-air-background-work`'s.

## Why

claude-agent-acp, the adapter Brindle runs Claude through, sends more to a client that declares JetBrains' AIR extensions (https://github.com/agentclientprotocol/claude-agent-acp/blob/main/docs/air-extensions.md, experimental, Apache-2.0) than to an ACP client that doesn't. Several of the user's complaints about agent zones come from what a plain client gets: Claude's model and effort selectors read `Default` with nothing saying what that is, a rate or usage limit is a line of agent text or a bare error, a compacted conversation shows as a tool call named "Compact conversation", a permission has only the tool's title, and a large Write sends the whole file twice. AIR gives each of these a structured form, and adds a predicted next prompt. Declaring AIR also changes what Brindle gets where it declares nothing more, so the change has to account for those differences too.

## What Changes

- **Brindle declares AIR.** `initialize` carries `_meta.jetbrains.air` `{version: 1, capabilities: ["diffPatch", "sessionFailure", "recommendedValue", "loadReplayEnd"]}` and ACP's own `clientCapabilities.session.compaction` and `clientCapabilities.session.promptSuggestions`. Everything that declaring AIR alone changes in claude-agent-acp's traffic (a permission's trimmed tool call, `_meta` keys left out of updates, no streamed subagent text, a predicted prompt requested every turn, archived conversations left out of lists, and the rest) is catalogued in the design, with what the reducer does so nothing Brindle shows today is lost.
- **Option values instead of `Default`.** With `recommendedValue`, Claude lists concrete model and effort choices and names the recommended one; each model choice also says which efforts it offers. The terminal server keeps the recommendation and the efforts with the option, and the option's menu marks the recommended choice with a muted `Recommended`. A mode of the full access kind reads its value in the destructive colour. A starting or kept value of `default` that the agent no longer lists counts as the recommendation, not as a value the agent lost.
- **Permission presentation.** A permission request's AIR record gives its title and a short reason; the conversation shows them as the request's title and description.
- **Diffs from Git patches.** With `diffPatch`, an edit's change arrives as a Git patch, which the terminal server reads into hunks with a pure parser. A patch it can't read is shown as a change that couldn't be shown, never as an empty file.
- **Failure records.** With `sessionFailure`, warnings and errors (limits, retries, overloads, connection loss) arrive as records with an id and a revision. Each is a new kind of conversation entry, drawn as an alert in the conversation, updated in place by a later revision, with the actions the agent offers that Brindle can run (Retry, New conversation). A turn ended by an error record fails as a turn answered with an error does, so a waiting prompt is held.
- **Compaction.** With `session.compaction`, a compaction is a new kind of entry, drawn as a marker line with its token counts and state, its summary readable in the zone's sheet.
- **The end of a load's replay.** With `loadReplayEnd`, the terminal server knows when a loaded conversation's history has all arrived, so updates that follow it and come before the load's answer are applied live rather than counted as replay.
- **A predicted next prompt.** The agent's prediction, read from ACP's standard `prompt_suggestions_update` in preference to AIR's `_meta` form (claude-agent-acp sends both; one shows), appears as AI Elements' Suggestion: an outline button above the prompt input that sends it as a prompt in one press while no turn runs, and is a keyboard stop. A sent prompt clears it. Each prediction costs one more Claude request per turn, so `[agent] prompt_suggestions = false` turns it off: Claude is then asked for none, and none is shown (user, 2026-12-06; default on).
- **Presentation hints.** A command's description (which becomes its tool line's title, the command moving to the tool call sheet's header), an MCP tool's server and tool, a skill's name, a mode's kind (standard, plan, auto review, full access), and which slash commands are skills are kept and drawn where the design says.
- **Client protocol 4 and its transcript are amended in place** (both unreleased): two entry kinds (`failure`, `compaction`), three events (`revised`, `compacted`, `suggested`), optional fields on the permission and tool entries, session options, option choices and slash commands, and one client message (`AGENT_RETRY`).

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-sessions`: the ACP client's `initialize` (the AIR declaration, `session.compaction` and `session.promptSuggestions`); reading AIR records and falling back to the standard fields; hunks from a Git patch; failure records, compaction entries and the predicted prompt in the log; the end of a load's replay; recommended values and efforts on options; the permission record; tool hints; what the server keeps of `session_info_update` once it reads some of its keys; retrying a failed turn.
- `agent-zones`: failure records, compaction lines, the predicted prompt's suggestion button, the permission's title and description, a change that couldn't be shown, the tool hints, skills in the slash menu, option values with a recommendation and its mark, a full access mode, and the failure actions.
- `ui-components`: the alert's actions, suggestion buttons, a menu item's mark, and a footer item's destructive value.
- `configuration`: `[agent] prompt_suggestions`, the predicted prompt's off switch (default on).
- `command-line`: the dump's failure, compaction and suggestion lines, and the new fields on option, tool, permission and command lines.

## Impact

- **`brindle-transcript`:** `Entry::Failure`, `Entry::Compaction`, `Event::Revised`, `Event::Compacted`, `Event::Suggested` and their fold; optional `description` on `Entry::Permission`, `hint` on `Entry::Tool`, `recommended` on `SessionOption`, `efforts` and `mode` on `OptionChoice`, `skill` on `SlashCommand`; fixtures under `tests/fixtures/v4/`, fuzz cases and fold tests.
- **`brindle-remote-protocol`:** `AGENT_RETRY`, with its transcript test and fuzz case.
- **`brindle-remote-agent`:** a new pure `acp/air.rs` (reading the `jetbrains.air` namespace and its records) and `acp/patch.rs` (Git patches into hunks, which `agents-acp-v2` reuses for v2's `diff` patches); `acp/v1/encode.rs` (the declaration), `acp/v1/decode.rs` (the records on each message, `compaction_update`, `compaction_summary_chunk`), `acp/forms.rs`, `acp/dialect.rs`, the reducer (`reduce/`), `acp/limits.rs`, and the fake ACP agent's script.
- **`brindle-ui`:** `Alert` gains its reference's action slot; a new `Suggestions` row (Suggestion); `MenuItem::mark` and the footer item's value tone (Brindle additions G21 and G22).
- **`brindle`:** `src/agent/model/` (blocks, dump, a failure's actions, the suggestion), `src/agent/commands.rs`, `src/agent/tool.rs`, `src/agent/view.rs`; `docs/reference/debug-hooks.md`, `docs/code-map.md`, `docs/manual-checks/`.
- **Tests:** unit tests for each pure rule, reducer tests from recorded AIR traffic (`remote-agent/tests/fixtures/acp/`), transcript fixtures, real-core view tests with the fake agent scripted to send AIR, and a manual check against Claude.
- **Cost:** declaring AIR makes claude-agent-acp ask Claude for a predicted prompt after each turn, one more model request per turn on the user's account.
- No new dependency.

## Licensing

The AIR doc is part of an Apache-2.0 repository and sets no terms of its own. Brindle is MIT OR Apache-2.0. Brindle implements the wire contract from its description: these artifacts and the code paraphrase it and link it, and never copy its text. Short identifiers (method names, keys, enum values) are used as the wire needs them.
