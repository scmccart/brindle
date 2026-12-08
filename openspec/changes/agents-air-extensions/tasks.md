# Tasks

The user answered design.md's open questions 1 to 11 by 2026-12-06. Before starting, check that `agents-ui-reference-gaps` has landed (its `OptionDefault`, `ZoneSheet`, the tool call sheet's header and Confirmation's place). The reference is pinned at shadcn-ui/ui `c1ead5c92572ce6e95dc7bb3221feaf2b3aa59a7`, Radix base, Vega style. The AIR doc is Apache-2.0: paraphrase and link it, never copy its text into a Brindle file (identifiers are fine). The repo is not rustfmt-formatted: never run `cargo fmt`.

## 0. The user's answers

- [x] 0.1 Record the user's answer to each open question in design.md with the date (1: Suggestion, no longer G20; 2: G21, a muted `Recommended` mark; 3: G22, the destructive value; 4: `commandTitle` as the line's title; 5: `Reason: … · summary`; 6: Retry and New conversation; 7: the off switch; 8: declare `session.promptSuggestions` and prefer `prompt_suggestions_update`; 9: subagent text; 10: plans per review; 11: amend `agents-ui-reference-gaps` decision 7). Update the spec deltas and the tasks below to match. Verify `openspec validate agents-air-extensions --strict` passes.

## 1. Shared contracts: captures, the transcript and the client protocol

- [x] 1.1 Write `scripts/capture-air.py` on `scripts/acpclient.py`, an `initialize` carrying this change's declaration (design decision 1), with scenarios:
  - an Edit and a Write approved, and a Write without approval;
  - a rejected ExitPlanMode and an approved one;
  - an MCP call and a Skill call;
  - a Bash call with a description;
  - a manual `/compact`;
  - a turn that hits a limit, or a forced overload if the account allows;
  - a `session/load` of a conversation with a failure in it;
  - the options at `session/new` and after a model switch;
  - a second turn after a predicted prompt (both its forms, `prompt_suggestions_update` and `_meta.promptSuggestions`, and their order).

  Then **in the main session** (subagents never run real agents), ask the brindle-windows session to run it against claude-agent-acp, and also once with the old declaration. Save the logs as `remote-agent/tests/fixtures/acp/claude-agent-acp-<version>-air-<scenario>.log`. Note in design.md which keys arrived, whether reviews pile up as plans (A8), and what a Write's permission request carries (A1). Verify each log replays through the existing capture tests' reader.
- [x] 1.2 Add `Failure`, `FailureCategory`, `Severity`, `FailureAction`, `Entry::Failure` and `Event::Revised { id, failure }` to `brindle-transcript` (`event.rs`, `fold.rs`). The fold refuses `Revised` on a non-failure entry or with a revision not above the entry's (`FoldError`). Verify fold unit tests for each refusal, a new fixture under `tests/fixtures/v4/`, a `fuzz.rs` case, and every existing fixture byte for byte.
- [x] 1.3 Add `Entry::Compaction` (`CompactionStatus`, `CompactionTrigger`, `CompactionFacts`), its summary grown by `Appended`, and `Event::Compacted { id, status, facts, error, clear_summary }`. Verify fold tests (append, clear then append, a `Compacted` on another kind refused), a fixture, a fuzz case, and that a page and a replay of a compaction fold to the same entry.
- [x] 1.4 Add the transcript's `suggestion` and `Event::Suggested { text }` (omitted text clears), carried in a page and a replay after the window. Verify fold tests, a fixture, and the paging property tests with a suggestion set.
- [x] 1.5 Add the optional fields, each omitted when unset:
  - `description` on `Entry::Permission`;
  - `hint: Option<ToolHint>` on `Entry::Tool` and `Event::ToolChanged`;
  - `recommended` on `SessionOption`;
  - `efforts: Option<ChoiceEfforts>` and `mode: Option<ModeKind>` on `OptionChoice`;
  - `skill: Option<SkillMark>` on `SlashCommand`.

  Verify a fixture with each set, the existing fixtures unchanged, and fuzz cases.
- [x] 1.6 Add `AGENT_RETRY { req, session, entry }` (client → core, protocol 4) to `remote-protocol/src/client.rs`, with its row in the module's message table. Verify its transcript test in both directions and a `fuzz.rs` case.
- [x] 1.7 Note in `brindle-transcript`'s crate doc, `remote-protocol`'s client doc and `docs/code-map.md`'s transcript entry that this change amends protocol 4 in place (design decision 14). Verify `cargo test -p brindle-transcript -p brindle-remote-protocol` passes.

- [x] 1.8 The predicted prompt's off switch (design decision 8): `Suggestions { On, Off }` as an optional field on `SPAWN_AGENT` and the continue requests in `remote-protocol/src/client.rs`, omitted when `On`. Verify a transcript fixture with `Off`, and that the existing fixtures decode as `On`.

## 2. Pure modules of the terminal server

- [x] 2.1 Add `acp/air.rs` (a whole pure module), with `AirRecord<T>`, `Unread`, and one reader per record (`diff_patch`, `permission`, `recommended_value`, `reasoning_efforts`, `session_failure`, `context_compaction`, `load_replay_end`, `prompt_suggestion`, `tool_hint`, `mode_kind`, `command_skill`), each taking a `&Value`. Add it to `fcis`'s whole pure modules table and `PURE_MODULES`. Verify:
  - unit tests per reader for `Read`, a namespace of version 2, a record of version 2, a malformed record and unknown keys;
  - a property test that no reader panics on arbitrary JSON;
  - `the_pure_modules_read_nothing_ambient` and `acp_versions_stay_in_their_modules`.
- [x] 2.2 Add `acp/patch.rs` (a whole pure module): `file_change(patch, path) -> Result<FileChange, PatchRefusal>` (design decision 5), lines cleaned and bounded as `diff::hunks` bounds them. Join the same table. Verify:
  - unit tests for a modify, an add, a delete, a quoted path, a path with a space, `\ No newline at end of file`, several hunks, and each `PatchRefusal`;
  - a property test that the parsed hunks applied to a random old text give the new text that `diff::hunks` produced a patch for;
  - the captures' patches give the same hunks as `diff::hunks` of their texts.
- [x] 2.3 Add `acp/limits.rs` rows: a failure entry, `Revised` within `MAX_EVENT`, a compaction entry and `Compacted`, `MAX_SUGGESTION` (4 KiB), a hint's fields at `FIELD_LIMIT`, efforts at `MAX_CHOICES`, and `MAX_PATCH` (8 MiB). Add a case for each in its tests. Verify `cargo test -p brindle-remote-agent acp::limits`.

## 3. Decoding and the reducer

- [x] 3.1 In `acp/v1/encode.rs`, add the AIR declaration, `session.compaction` and `session.promptSuggestions` to `initialize` (design decision 1), and update the module doc. Verify the pinned-bytes test, with terminals and without.
- [x] 3.2 In `acp/v1/decode.rs`, read each message's `_meta` through `acp/air.rs`:
  - a `diff` item: `ToolItemForm::Patched`, or `Unavailable` (design decisions 3 and 5);
  - a permission's presentation;
  - a tool call's hint;
  - an option's recommendation and a choice's efforts and mode kind (config options and v1 modes);
  - a command's skill.

  Update `acp/forms.rs` and `acp/dialect.rs`. Verify decoder unit tests for each, with and without the record, and the captures of task 1.1 decoding with no `BadParams`.
- [x] 3.3 Decode `compaction_update` and `compaction_summary_chunk` (through the schema crate's v1 types), and the prompt answer's failure record (`Dialect::prompt_result` returning `Answered { stop, failure }`). Verify decoder tests, an unknown compaction status kept by name, and an answer without `_meta` unchanged.
- [x] 3.4 In `reduce/tools.rs`, turn `Patched` into a `FileChange` through `patch::file_change`, with the diff memo keyed by the patch's digest. A refusal or `Unavailable` becomes the text item `[the change to PATH couldn't be shown]`. Verify reducer tests for a patch, a refused patch, a placeholder never read as an empty file, and the Write and Edit captures.
- [x] 3.5 In `reduce/permission.rs`, take the request's title from a read presentation and keep its description; read and drop `defaultToNo`. Verify tests for a record, no record, a version-2 record, and the ExitPlanMode capture's `Ready to code?`.
- [x] 3.6 Add `reduce/failures.rs`: a record from `session_info_update` adds or revises a failure entry, found by scanning the log for its incident; a same or lower revision is ignored; an unreadable record adds a warning notice. In `reduce/turn.rs`, an error record on the prompt's answer ends the turn as `Failed` with its title, a warning by its stop reason, and an unreadable one as `Failed` (design decision 7). Verify:
  - tests for a new incident, a revision, a stale revision, two incidents with equal titles, and a muted replay counting records;
  - a waiting prompt held after an error record, and sent after a warning record;
  - the limit capture.
- [x] 3.7 Compaction in the reducer: the first update or chunk adds the entry, later ones emit `Compacted`, chunks `Appended`, a summary replacement clears then appends, facts come from the AIR record. Verify tests for each, an unknown status, and the `/compact` capture.
- [x] 3.8 The predicted prompt (design decision 8):
  - in `acp/v1/decode.rs`, read `prompt_suggestions_update` by hand from the raw JSON (the schema crate's type is behind `unstable_prompt_suggestions`, which stays off) into `forms::Update::Suggested { text, from: SuggestionForm::Standard }`: the first suggestion whose text blocks, joined, aren't blank, other blocks skipped, cut at 4 KiB; any other shape ignored, never a session failure;
  - the `_meta.promptSuggestions` form read through `acp/air.rs` and always taken out of `session_info_update`;
  - in the reducer, `standard_seen` set by the first standard update, after which the `_meta` form is ignored; `Suggested` only when the text changes; cleared by `send_prompt`; either form ignored while a turn the server sent is live.

  Verify decoder tests (a blank first suggestion, a non-text block skipped, an empty list, a text cut at 4 KiB, `suggestions` not an array, a property test over arbitrary JSON), reducer tests for each rule, both forms with the same text giving one `Suggested`, differing forms after `standard_seen`, the `_meta` form alone, and the capture of task 1.1.
- [x] 3.9 The replay's end: `Phase::Loading` gains `end: ReplayEnd { Open, Seen }`. After `Seen`, updates are applied live and the muted count stops. Checkpoint it in `checkpoint/state.rs`. Verify tests for a muted and a shown load with updates after the end, a failed load after the end, the key ignored outside a load, and a checkpoint round trip.
- [x] 3.10 Options in `reduce/options.rs`:
  - keep `recommended` and `efforts` as decision 4 says;
  - `resolve_defaults` fills `OptionDefault` from the current model choice's efforts;
  - `starting_value` treats `default` as met when the option has a recommendation and no `default` choice.

  Verify unit tests for each rule, a recommendation that isn't a choice, the options capture, and the starting-values tests with `model = "default"`.
- [x] 3.11 In `reduce/info.rs`, take the read keys out before keeping the rest; merge `jetbrains.air` key by key; drop an `air` object left with only `version` (design decision 12). Verify `merge` tests for each, and the existing session-info tests unchanged.
- [x] 3.12 Tool hints in the reducer: set from `tool_call`, changed by an update that carries one, kept by one that doesn't (A2). Verify tests for each kind and the MCP, Skill and Bash captures. Also verify a test that a trimmed permission request keeps the entry's diff (A1).
- [x] 3.13 Retry in the reducer: `AGENT_RETRY` for a user entry adds a new user entry with its text and attachments and sends it, and is refused with a reason when the entry isn't a user entry, a turn runs, a prompt waits, or the agent isn't ready. Verify reducer tests for each, and that the kept attachments' references count the new entry.

- [x] 3.14 With `Suggestions::Off`, add `_meta.claudeCode.options.promptSuggestions: false` to `session/new`, `session/load` and `session/resume`, and drop both `prompt_suggestions_update` and `_meta.promptSuggestions` without a `Suggested` event (the `initialize` declaration unchanged). Verify reducer tests for both scenarios in `agent-sessions`' "Predicted prompts can be turned off".

## 4. Pure rules in the app

- [x] 4.1 `src/agent/model/failure.rs` (pure): `shown_actions(entry, log, zone)`, giving Retry and New conversation on the newest failure only, while no turn runs and the agent is ready, and never Login. Verify unit tests for each rule, an older record, a turn running, and a record with no user entry before it.
- [x] 4.2 `src/agent/model/suggestion.rs` (pure): `shown_suggestion(turn, agent, slot, setting, suggestion) -> Option<&str>` (design decision 8: no turn working, blocked or cancelling, the agent ready, the slot empty, the setting on; the input's draft doesn't matter), and the button's one-line label (each run of line breaks a space). Verify unit tests over each turn state, the agent not ready, a queued and a held prompt, the setting off, a draft in the input, and a label of several lines.
- [x] 4.3 In `src/agent/model/blocks.rs` and `src/agent/tool.rs`:
  - a failure block (severity, title, details, shown actions);
  - a compaction block (the marker's text from status and facts, through the context badge's token format);
  - the pending permission's description joined with the call's summary, `Reason: … · summary` (open question 5);
  - a tool line's title, description and icon from its hint: `tool::line_title(entry)` the `commandTitle` when there is one, else the call's title; the description the summary alone; the tool call sheet's header still the call's own title, the command (open question 4).

  Verify unit tests for each, a command with and without a `commandTitle`, a revision redrawing one block in place (a splice of that entry alone), and a failure block drawn at `quiet` verbosity.
- [x] 4.4 In `src/agent/commands.rs`:
  - group the slash list's rows under `Commands` and `Skills` when both kinds show;
  - `shown_option` gives each menu choice a `recommended` flag (the option's `recommended`), drawn as the `Recommended` mark (G21, design decision 4);
  - `shown_option` gives the mode option's value the destructive tone while the current choice's mode kind is `FullAccess` (G22, design decision 9).

  Verify unit tests for both kinds, one kind, narrowing across groups, a recommended choice and none, and a full access mode and a standard one.
- [x] 4.5 Add `ZoneSheet::Compaction { entry }` to `src/agent/model/sheet.rs`; a compaction entry leaving the zone closes it. Verify its unit tests.
- [x] 4.6 The dump (`src/agent/model/dump.rs`): `--- entry N failure …`, `--- failure-details`, `--- entry N compaction …`, `--- suggestion` while the button shows, ` recommended=` on options, ` hint=` and a command's ` command-title=` on tools, ` description=` on permissions, and ` skills=N` on commands. Update `docs/reference/debug-hooks.md` in the same commit. Verify the dump's unit tests.

- [x] 4.7 `[agent] prompt_suggestions` in `src/config.rs` (bool, default `true`, read as the other `[agent]` keys are) into `Suggestions`. Pass it to the spawn and continue requests, make `shown_suggestion` show nothing when it's `Off`, and apply a reload to open zones. Add ` suggestions=off` to the dump's `--- agent` line, and the key to README.md's `[agent]` keys with its cost. Verify config unit tests (default, `false`, a wrong type), a `shown_suggestion` test with `Off`, and a model test that a reload hides a shown suggestion.

## 5. Components, the server's shell and the zone

- [x] 5.1 `brindle-ui`'s `Alert` gains the action slot (following shadcn's `AlertAction`, https://ui.shadcn.com/docs/components/radix/alert): outline `sm` Buttons, each a keyboard stop by the owner's focus handle, asking the owner by key. Add a gallery entry, a `TestAppContext` test by `debug_selector`, and `ui/README.md`'s entry. Verify `cargo test -p brindle-ui alert`.
- [x] 5.2 `brindle-ui`'s `PromptInput` suggestion list gains groups with headings (following Command's `CommandGroup`, https://ui.shadcn.com/docs/components/radix/command), the highlight moving across them. Add a gallery entry, a test, and the README entry. Verify `cargo test -p brindle-ui prompt_input`.
- [x] 5.3 Add lucide `plug` and `sparkles` to the icon set. Verify the icon test lists them.
- [x] 5.4 `brindle-ui`'s `Suggestions` (new, `ui/src/components/suggestion.rs`, `//! Follows: https://ui.shadcn.com/docs/ai-elements/radix/suggestion`): a row of outline `sm` Buttons (`shrink-0`), each label one line, the row scrolling sideways when they don't fit, each a keyboard stop by the owner's focus handle asking the owner with its suggestion. List the missing `scroll-fade-x` as a constraint in `ui/README.md`. Add a gallery entry, a `TestAppContext` test by `debug_selector` (a press and enter asking the owner), and the README entry. Verify `cargo test -p brindle-ui suggestion`.
- [x] 5.5 `brindle-ui`'s `MenuItem::mark` (Brindle addition G21: a muted mark at the item's end in `DropdownMenuShortcut`'s place and look) and `FooterItem::Select`'s value tone (Brindle addition G22: the value in the destructive colour, the label muted). Add both to `ui/README.md`'s Brindle additions with `//! Brindle addition` notes, gallery entries and tests. Verify `cargo test -p brindle-ui menu prompt_input` and `brindle_additions_are_listed`.
- [x] 5.6 In the server core, route `AGENT_RETRY` to the session's reducer and answer `OK` or `ERROR` with its reason. Verify a core test with the fake agent receiving the retried prompt.
- [x] 5.7 Compose the zone in `src/agent/view.rs`:
  - the failure Alert at its place, its actions on the keyboard path after pending permissions;
  - Retry sending `AGENT_RETRY`, a refusal on the notice line;
  - New conversation running the zone's existing action;
  - the compaction Marker (separator, spinner and shimmer while running, destructive when failed, `on_press` opening the sheet with the summary in a `MessageScroller`);
  - the `Suggestions` row above the prompt input from `shown_suggestion`, a press sending the prediction through the zone's submit path with no attachments, the draft left as it is, the button on the keyboard path right after the prompt input;
  - the option menus' `Recommended` mark and the full access mode's destructive value;
  - a tool line's title from `tool::line_title`, the sheet's header the command.

  Verify `TestAppContext` view tests for each (failure drawn and revised, Retry sent, the suggestion pressed and sent with a draft kept, tab from the prompt input to the suggestion and enter sending it, no suggestion while a turn works or with the setting off, the recommended mark, the full access value, a described command's line and sheet header, the compaction sheet). Add the new parts to `docs/code-map.md`'s agent zone entry.

## 6. Integration

- [x] 6.1 Regression for other agents: feed the recorded Codex, Copilot, Antigravity and older claude-agent-acp captures through the decoder and reducer. Verify their events are the same as before this change (a snapshot taken at the start of group 3), so declaring AIR and reading `_meta` changed nothing for them.
- [x] 6.2 In `remote-agent/tests/agents.rs`, with the fake ACP agent: `initialize` carries the declaration (`expect` and `record`); a scripted error record on a prompt's answer holds a waiting prompt; a revision updates its entry; a compaction; `loadReplayEnd` before a load's answer; the retry over the client protocol. Verify `cargo test -p brindle-remote-agent --test agents air`.
- [x] 6.3 Real-core view tests (`src/agent/view/tests/real_core/`, a new `air` module) with the fake agent scripted to `send` AIR keys taken from the captures: Claude's options with no `Default`, a patch's diff and an unreadable one, a permission's title and reason, a failure's alert with Retry pressed and the agent receiving the prompt, a compaction line, the predicted prompt sent in both forms showing one suggestion button whose press reaches the agent as a prompt, and skills grouped in the slash list. Verify they pass on Linux and Windows CI.
- [x] 6.4 Document in `docs/reference/e2e.md`, "The fake ACP agent", how a script sends AIR records (`send` of a captured line), with one example. Verify the example matches a script in 6.2 or 6.3.

## 7. Manual checks

- [x] 7.1 Add to `docs/manual-checks/README.md` the checks only a person can make: pressing the predicted prompt's button, a compaction line and an alert's Retry with a real pointer, reaching the suggestion with real Tab and enter, and the look of a failure alert, a compaction line, the suggestion button (a long prediction scrolling sideways), the `Recommended` mark and a full access mode's value. Verify each item names its steps and the expected look.
- [ ] 7.2 **In the main session**, ask the brindle-windows session (or the user, with `scripts/run-throwaway.sh`) to run a real Claude agent zone through:
  - the model and effort selectors (no `Default`, and the effort Claude reports in `/status`);
  - an Edit and a Write with approvals;
  - a permission's reason;
  - a `/compact`;
  - a predicted prompt after the second turn, shown once as a suggestion button, and pressed;
  - a described Bash call (its line's title, its sheet's command);
  - a continue of that conversation.

  Note the results in design.md. Verify each item is checked or filed as a follow-up.

## 8. Coordination with other changes

- [x] 8.1 Amend `agents-ui-reference-gaps` decision 7 and its task 2.5 (open question 11, decided as recommended) to say that with `recommendedValue` claude-agent-acp removes Claude's `default` rows, that this change fills `OptionDefault` only from a model choice's `reasoningEfforts` when an effort `default` row remains, and that it adds `SessionOption.recommended`. Done on 2026-12-06 with the edit recording the answers. Verify `openspec validate agents-ui-reference-gaps --strict`.
- [x] 8.2 Add to `agents-air-session-management`'s proposal the side effects it inherits (A11: archived conversations left out of lists and the title prefix dropped; A12: `session/delete` archives), and to `agents-air-background-work`'s A5 (no streamed subagent text) and A8 (a plan per review). Verify both proposals name design decision 2's rows by number (they are proposal only, so `openspec validate` doesn't apply).
- [x] 8.3 Note in `agents-acp-v2`'s proposal (question 3, or its design when written) that `acp/air.rs` and `acp/patch.rs` serve v2, and that v2's compaction, turn errors and diff patches map onto `Entry::Compaction`, `Entry::Failure` and `patch::file_change` (design decision 15). Verify the note names the extensions claude-agent-acp's v2 core serves and those it leaves to v2.

## Workflow follow-up

- Land as the user's usual flow: a branch, the implementation commit(s), the archive commit on the same PR, squash-merged by the user.
- Offer to reinstall the user's daily Brindle (`scripts/install.sh`) once merged.
