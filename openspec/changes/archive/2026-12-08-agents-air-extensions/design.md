# Design

## Context

See proposal.md for why. This design rests on:

- **The AIR doc** (https://github.com/agentclientprotocol/claude-agent-acp/blob/main/docs/air-extensions.md, read 2026-12-06 from the main branch). It describes claude-agent-acp alone. In outline:
  - A client is AIR when its `initialize` declares `clientCapabilities._meta.jetbrains.air` with an integer `version` of at least 1 and a `capabilities` array; a malformed declaration enables nothing.
  - Some extensions need their capability named in that array; others apply to every AIR client.
  - Every payload sits in `_meta.jetbrains.air` beside `version: 1`, merged into an existing `_meta`.
  - A client that isn't AIR (Zed, and Brindle today) gets the upstream fields and Zed's conventions, and no AIR key.
- **What Brindle reads today** (2026-12-06):
  - `acp/v1/encode.rs` declares `auth.terminal`, `session.configOptions.boolean`, `plan`, and `terminal` when the session allows terminals. No `_meta`, no `session.compaction`, no form elicitation, no `_meta.terminal_output`.
  - `acp/v1/decode.rs` reads a tool call's `_meta` only for Codex's terminal keys (`terminal_info`, `terminal_output_delta`, `terminal_exit`); it reads no `_meta.claudeCode.*` key anywhere.
  - A tool call update's absent fields keep their values (`Patch::Keep`). A permission request's `toolCall` is applied to the entry it names as an update, never changing its title, kind or status (`reduce/permission.rs`).
  - A `diff` item's old and new texts become hunks through `acp/diff.rs` (`similar`).
  - `session_info_update` keeps every key it doesn't type, `_meta` merged by namespace (`reduce/info.rs`).
  - A prompt answered with a JSON-RPC error fails the turn (`TurnState::Failed`) and holds a waiting prompt (`reduce/turn.rs`).
  - Session options keep `value`, `name`, `description` and `group` per choice (`transcript/src/event.rs`).
- **`agents-ui-reference-gaps`** (unarchived, read 2026-12-06):
  - `SessionOption.default: Option<OptionDefault { choice, resolves_to }>`, read by its `shown_option` (its decision 7). Its decision 7 was amended on 2026-12-06 (open question 11) to say what decision 4 here says: `recommendedValue` removes Claude's `default` rows, and this change fills `OptionDefault` only from a model choice's `reasoningEfforts`.
  - `ZoneSheet` (`Closed`, `Attachment`, `Tool`, `Relayed`) in `src/agent/model/sheet.rs`, and the tool call sheet's header: the call's title, `font-mono` for an `execute` call (its decision 5).
  - The pending permission in its tool call's place, its description the call's summary (its decision 2).
- **The schema crate** (`agent-client-protocol-schema` 1.22.0) has `CompactionUpdate` and `CompactionSummaryChunk` in v1 without a feature. Its `PromptSuggestionsUpdate` is behind `unstable_prompt_suggestions`, which Brindle doesn't enable, so Brindle reads `prompt_suggestions_update` by hand (decision 8).

## Goals / Non-Goals

**Goals:**
- Declare AIR in every `initialize`, and lose nothing Brindle shows today to what that declaration alone changes (decision 2).
- Read each extension in scope into Brindle's own closed types at the decoder, and fall back to the standard field whenever a record is absent, of another version, or malformed (`types R6`, `railway R5`).
- Every new decision is a pure function or a GPUI-free model with unit tests; the reducer stays pure, and the view composes (`fcis R1`–`R3`, `design R5`).

**Non-Goals:**
- Any extension of `agents-air-session-management` or `agents-air-background-work`: rewind, fork, the session index, async tasks, subagents (`nativeSubagentSessions`, `backgroundSubagents`), the plan file, the file-change report, the goal.
- `rawInputRendering`, `planFile`, `asyncTasks` and `knownModels` (not declared; decision 1).
- ACP's `session.notices` and form elicitation. (ACP's `session.promptSuggestions` is in scope: open question 8, decision 8.)
- Reading the agent's own AIR declaration (`initialize`'s `_meta.jetbrains.air.capabilities`). Brindle reads records wherever they come, and an agent sends them only to a client that declared them.
- Mapping ACP v2's own compaction, failure and patch forms: `agents-acp-v2` maps them onto the entries this change adds.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `Entry::Failure`, `Entry::Compaction`, `Event::{Revised, Compacted, Suggested}`, the new optional fields; fold, bounds, encodings | pure | `brindle-transcript` (`event.rs`, `fold.rs`, `page.rs`) |
| `AGENT_RETRY` | codec | `brindle-remote-protocol` (`client.rs`) |
| The AIR namespace and its records read from a `_meta` value: `AirRecord<T>`, each record's reader | pure, whole module | `brindle-remote-agent`, new `acp/air.rs` |
| A Git patch into a `FileChange` | pure, whole module | new `acp/patch.rs` |
| The declaration; each message's `_meta` handed to `acp/air.rs`; `compaction_update` and `compaction_summary_chunk`; `prompt_suggestions_update` read by hand from the raw JSON | decoder and encoder | `acp/v1/encode.rs`, `acp/v1/decode.rs` |
| The forms the records become | forms | `acp/forms.rs`, `acp/dialect.rs` |
| Applying them: entries, events, the replay end, the turn's ending, the retry | pure (the reducer) | `acp/reduce/` (`tools.rs`, `permission.rs`, `info.rs`, `turn.rs`, `lifecycle.rs`, `options.rs`, a new `failures.rs`) |
| Bounds for each new event and field | pure | `acp/limits.rs` |
| Retry's shell side: the client message to the reducer | shell | `server/core/` (the agent session's request handling) |
| A failure's shown actions; whether the suggestion button shows; compaction's line; the option's shown value, its recommended mark and the full access tone; the tool line's title, description and icon from its hint; skills in the slash list | pure, unit-tested | `brindle`: `src/agent/model/` (`blocks.rs`, new `failure.rs`, new `suggestion.rs`, `sheet.rs`), `src/agent/commands.rs` (options, and skills in the slash list), `src/agent/tool.rs` |
| `Alert`'s action slot; grouped suggestion rows; the Suggestion row; `MenuItem::mark`; a footer item's destructive value | components | `brindle-ui` (`alert.rs`, `prompt_input.rs`, new `suggestion.rs`, `menu.rs`) |
| Composing it; sending the suggestion and the retry | shell | `src/agent/view.rs`, `src/agent/mod.rs` |

No crate reference changes (`ports R1`–`R3`). `acp/air.rs` and `acp/patch.rs` name no ACP version, because AIR keys and Git patches are not v1's field names, so a v2 decoder calls them too (`ports R14`). Both join `fcis`'s whole pure modules table and `PURE_MODULES`.

## Decisions

### 1. What Brindle declares

`initialize` gains, inside `clientCapabilities`:

- `"_meta": {"jetbrains": {"air": {"version": 1, "capabilities": ["diffPatch", "sessionFailure", "recommendedValue", "loadReplayEnd"]}}}`, always (the user's decision 1);
- `"session": {"configOptions": {"boolean": {}}, "compaction": {}, "promptSuggestions": {}}`: ACP's own `compaction`, which claude-agent-acp's compaction form needs (the AIR record rides on it), and ACP's own `promptSuggestions`, so the prediction also comes as the standard `prompt_suggestions_update` (decision 8; the user's answer to open question 8).

The line stays hand-written in `acp/v1/encode.rs` with its exact bytes pinned by a test (as today).

Not declared, and why:
- `rawInputRendering`: Brindle draws `content` and shows raw input only for a call with no content, so it needs the agent's display copy.
- `planFile`, `asyncTasks`, `nativeSubagentSessions`, `backgroundSubagents`, `agentFileChangeReport`, `sessionIndex`, `sessionRewind`: the other AIR changes.
- `knownModels`: an agent-only marker.

The declaration doesn't depend on the profile or the agent. Nothing in the checkpoint records it: a core adopting a session whose agent an older core started (an upgrade, `process R12`) gets AIR records from that agent only if that core declared them, and the reducer reads both forms in every session (decision 3), so no session needs to know which it is.

- *Rejected:* declaring AIR per profile (the user's decision). *Rejected:* also declaring `rawInputRendering`: the content copy it removes is what Brindle's tool rows show.

### 2. What declaring AIR alone changes, and what the reducer does

These change for any AIR client, whatever capabilities it names. Brindle got the non-AIR form of each until now.

| # | What changes for an AIR client | What Brindle shows today | What the reducer does |
| --- | --- | --- | --- |
| A1 | A permission request's `toolCall` carries only its id, title and `rawInput`. An Edit or Write's `rawInput` leaves out the file text. `content` comes only with an exact preview patch, and only under `diffPatch`. | The request's content, locations and input merged into the tool entry. | Unchanged: an absent field keeps the entry's value (`Patch::Keep`). The Edit's own `tool_call` still carries its snippet diff. A Write's tool call shows no diff until its approval, so its pending request shows the change only because Brindle declares `diffPatch` (decision 5), and the two are declared together. A permission naming a call the log doesn't hold still adds one from the request's title (today's rule). |
| A2 | A `tool_call_update` leaves out `_meta` keys that didn't change (`claudeCode.*`, `jetbrains.air.*`, `is_mcp_tool_call`, `terminal_info`); the appended keys (`terminal_output`, `terminal_output_delta`, `terminal_exit`) are always sent. | Only the terminal keys are read. | A hint (decision 9) absent from an update keeps its value; it changes only when the update carries it. Terminal keys are unaffected. |
| A3 | No `rawInput: {}` on a streamed call's first report, and no partial input; `rawInput` once complete, again only when it changes. `rawOutput` only when no other field carries the result. | Raw input and result, shown only for a call with no content. | Nothing to do: fewer placeholder inputs, no lost content. A live Write shows its path and no input text until its diff arrives. |
| A4 | Some upstream `_meta` keys moved into the AIR namespace or are no longer sent (`_meta.kind` on modes, `_meta.contextCompaction` on a tool call, `_meta.goal`, `claudeCode.title`, `claudeCode.subagent`, `claudeCode.skill`, `claudeCode.skillPath`). The PostToolUse `claudeCode.toolResponse` holds only `status` and `isAsync`. | None of these is read. | Nothing. The AIR forms Brindle wants are read where they now are (decision 9). |
| A5 | A subagent's streamed text no longer goes to the root session without native subagents, `subagent-transcript` or `forwardSubagentText`. | A subagent's text interleaved as agent message chunks. | Nothing. The subagent's report still arrives in its Agent or Task call's content. The interleaved text is gone (open question 9). |
| A6 | A Task* plan that repeats the previous one isn't sent again. | The unnamed plan replaced whole. | Nothing: an equal plan changed nothing. |
| A7 | NotebookEdit is `kind: edit` with a title naming the cell and path, its source in `rawInput` and once in `content`. ExitPlanMode's rejection reason goes to `rawOutput` only. AskUserQuestion's title changes. | NotebookEdit as `other`; a rejection reason in content. | Nothing for NotebookEdit (better). ExitPlanMode's call keeps its plan copy in content, so its raw result isn't drawn. Brindle sends no feedback with a reject, so the reason is the adapter's fixed refusal and nothing the person wrote is lost. AskUserQuestion stays disabled, since Brindle offers no form elicitation (unchanged). |
| A8 | An approved plan's id is `plan-mode:<tool call id>` for an AIR client with plan operations (Brindle declares `plan`), not one `plan-mode`. | One `plan-mode` plan, replaced at each review. | Nothing in the reducer: each review is its own plan, kept until the agent removes it or the person dismisses it. Whether reviews pile up above the prompt is checked in the captures (task 1.1; risk below). |
| A9 | A predicted next prompt is requested from Claude after each turn, and sent as `session_info_update._meta.promptSuggestions` (and, since Brindle also declares `session.promptSuggestions`, as `prompt_suggestions_update`). | Nothing: no prediction was made. | Read and shown, one prediction from the two forms (decision 8). Each turn costs one more model request (proposal, Impact; open question 7). |
| A10 | Permission presentation (`_meta.jetbrains.air.permission`), per-model `reasoningEfforts`, mode and command `kind`, `commandTitle`, `mcp`, `skill`, `subagent`, `is_mcp_tool_call`, and question custom-answer keys are sent. | None arrive. | Read as decisions 4, 6 and 9 say; `subagent`, `is_mcp_tool_call` and the custom-answer keys are ignored. |
| A11 | `session/list` leaves out conversations whose title starts `[archived] `, and a loaded conversation's `session_info_update` title and `session/set_title`'s answer leave the prefix out. | Every conversation listed, titles as stored. | Nothing. A conversation archived in AIR or by that title prefix leaves the Conversations palette. `agents-air-session-management` owns archiving. |
| A12 | `session/delete` archives instead of deleting. | Brindle never sends `session/delete`. | Nothing, noted for `agents-air-session-management`. |
| A13 | Terminal channel details: an AIR client that declares `terminal_output_delta` gets appends, and a command ended without a result exits `1`, not `null`. | Brindle declares neither terminal `_meta` flag, so a command's output is a `console` code block in content. | Nothing today. A later change that declares a terminal flag reads the exit as `Exit::Code { 1 }`. |
| A14 | `initialize`'s answer carries `_meta.jetbrains.air` (`capabilities`, `goal`) and `_meta.steering`. | The schema crate ignores `_meta`. | Nothing. |

What the declared capabilities change (each on purpose, with its decision):
- `recommendedValue`: the `default` model and effort rows go, and Claude's effort is applied explicitly (`medium` unless set) where the SDK chose it before (decision 4).
- `diffPatch`: diff blocks carry placeholder texts beside the patch (decision 5).
- `sessionFailure`: a turn-ending failure comes as `end_turn` with a record instead of as a JSON-RPC error or agent text (decision 7). On a load, the replay drops Claude's duplicate limit text and sends the record.
- `loadReplayEnd`: one more `session_info_update` per load (decision 10).
- `session.compaction`: a compaction comes as `compaction_update`, not a tool call titled "Compact conversation" (decision 11).
- `session.promptSuggestions`: the prediction comes as `prompt_suggestions_update` too, beside the `_meta` form (decision 8).

### 3. Reading the AIR namespace: versions, unknowns, malformed records

`acp/air.rs` takes the `_meta` value a decoder holds and returns each record as `AirRecord<T>`:

```rust
enum AirRecord<T> {
    Absent,                    // no namespace, or no such key
    Read(T),                   // namespace version 1, record valid
    Unread { why: Unread },    // present, but another version or malformed
}
enum Unread { NamespaceVersion, RecordVersion, Malformed { what: &'static str } }
```

- The namespace is read only when `_meta.jetbrains.air.version` is the integer 1. A record that has its own `version` (`diffPatch`, `permission`, `contextCompaction`, `sessionFailure`'s parent record) is read only when that is 1 too.
- Unknown keys, in the namespace or in a record, are ignored. An unknown value of an enum Brindle maps (a failure category, a mode kind, a compaction trigger) becomes that enum's catch-all where it has one (`FailureCategory::Unknown`, `CompactionTrigger::Other { name }`). For a mode kind, which has no catch-all, the hint is left out.
- No reader panics or indexes; each returns `Unread` on any shape it doesn't expect (`railway R5`), and `fuzz`-style property tests feed each arbitrary JSON.
- What `Unread` does is the caller's, and always falls back to the standard field:

| Record | `Read` | `Unread` |
| --- | --- | --- |
| `diffPatch` | hunks from the patch (decision 5) | the change shown as unavailable, never the placeholder texts |
| `permission` | its title and description | the request's own title, no description |
| `recommendedValue`, `reasoningEfforts` | kept on the option or choice | left out |
| `sessionFailure` | an entry (decision 7) | a warning notice that the agent reported a failure Brindle couldn't read; on a prompt's answer the turn fails with those words |
| `contextCompaction` | the entry's facts | the entry without facts (status and summary from the standard fields) |
| `loadReplayEnd` | the replay's end | ignored (the load's answer ends the replay, as today) |
| hints | kept on the entry, choice or command | left out |

Only the `diffPatch` and `sessionFailure` cases add something visible; the rest are the standard form unchanged.

### 4. Recommended values and efforts (the hand-off from `agents-ui-reference-gaps`)

With `recommendedValue`, claude-agent-acp removes the `default` row of the model and effort selectors when it can map it to a named choice, and names the recommendation in the option's `_meta.jetbrains.air.recommendedValue`. Every model choice carries `_meta.jetbrains.air.reasoningEfforts` `{values, recommended}` for an AIR client.

Brindle's forms:

- `SessionOption.recommended: Option<String>`: kept only when it names one of the option's choices, else left out. It is independent of `current`.
- `OptionChoice.efforts: Option<ChoiceEfforts { values: Vec<String>, recommended: String }>`: kept only when `recommended` is one of `values`. At most `MAX_CHOICES` values, each cut at `FIELD_LIMIT`.

**How this meets `agents-ui-reference-gaps` decision 7.** That decision expected this change to fill `default: OptionDefault { choice, resolves_to }` from `recommendedValue`. The wire doesn't allow that: with the capability, the `default` row is gone, so there is no stand-in `choice` left to resolve. Without the capability, nothing names what it resolves to. So:

- With the row removed, the button already reads a concrete choice (the agent's `current`) and the menu has no `Default`. `OptionDefault` stays unset, and `shown_option`'s unset branch draws it as the agent sent it. The user's complaint is fixed at the source.
- `default` is filled in one case only. The thought-level option still lists a choice whose value is `default`, and the current model choice's `efforts.recommended` is one of that option's choices. Then `default = OptionDefault { choice: "default", resolves_to: recommended }`. This is claude-agent-acp's own rule: the current model's recommended effort is the effort option's recommendation, and with the capability the adapter applies it. That covers an adapter that keeps the effort row (a model with effort support whose row it didn't remove), and v2's core.
- The model option's `default` row, when kept (the adapter couldn't map the recommendation), gets no `OptionDefault`: nothing names its model. It shows as `Default`, labelled, by decision 7's fallback.
- The reducer computes `default` (pure, `reduce/options.rs`, `resolve_defaults(options) -> options`) each time options arrive, so `brindle` reads it and never derives it.

`agents-ui-reference-gaps` decision 7 and its task 2.5 were amended on 2026-12-06 to say this (open question 11, decided as recommended). Its `OptionDefault`, `shown_option` and dump fields are unchanged.

**A recommended choice in the menu** (the user's answer to open question 2). Model Selector's menu has no "recommended" mark, so the mark is a Brindle addition, **G21**: in an option's menu, the item whose value is the option's `recommended` reads a muted `Recommended` after its name, at the item's end where `DropdownMenuShortcut` sits and in its look (`brindle-ui`'s `MenuItem::mark`, drawn as the shortcut slot is). Pure: `shown_option` (`agents-ui-reference-gaps` decision 7) gives each menu choice a `recommended` flag. The palette's Agent Options… lists the choices as before. `recommended` is also dumped (`--- option … recommended="VALUE"`).

- *Rejected (user, 2026-12-06):* no mark, the recommendation in the dump alone.

**Starting and kept values of `default`.** A profile's starting value or a kept value naming a choice `default` is not lost when the agent drops that row: today it would be reported as a value the agent no longer offers. Pure rule in `reduce/options.rs` (`starting_value`): when an option has `recommended` and no `default` choice, a value `default` is already met, so nothing is set and nothing is said. Any other value the agent no longer lists is reported as today.

**The effort the agent runs.** With the capability, claude-agent-acp applies the shown effort (the recommendation when nothing is set) to Claude at a session's start and at a model switch, where without it the SDK chose. A conversation with no effort set may run at a different effort than before. That is what the selector shows, and the manual check confirms it (task 7.2).

### 5. Diffs from Git patches

`acp/v1/decode.rs` reads a `diff` item's `_meta` through `acp/air.rs`:
- no `diffPatch` → `ToolItemForm::RawDiff` (today);
- `Read(patch)` → `ToolItemForm::Patched { path, patch: String }`;
- `Unread` → `ToolItemForm::Unavailable { path }`.

The placeholder `oldText: null` and `newText: ""` are never read once the key is present.

`acp/patch.rs` (pure, whole module) turns one patch into a `FileChange`, or refuses it:

```rust
fn file_change(patch: &str, path: &str) -> Result<FileChange, PatchRefusal>
enum PatchRefusal { NoFile, SeveralFiles, NoHunk, BadHunkHeader, CountsDisagree, Binary, Rename, TooLarge }
```

- **Headers:** `diff --git`, an optional `new file mode`, `deleted file mode` or `index` line, then `---`/`+++`. `/dev/null` as the old side is `FileOp::Add`; as the new side, `FileOp::Delete`; otherwise `Modify`. Git's quoted paths are unquoted. The tab ending a path with a space is dropped. A rename, copy or binary patch is refused (the adapter never sends one).
- **Hunks:** each `@@ -a[,b] +c[,d] @@` starts a hunk at `a` and `c`. Its lines are context, removed and added. `\ No newline at end of file` is skipped. The lines must match the header's counts, else `CountsDisagree`.
- **Bounds:** lines are cleaned and kept as `diff::hunks` keeps them, until `ITEM_LIMIT` as `Hunk::wire_len` counts, the rest counted in `omitted`. The parse reads at most the text it is given (the decoder caps a patch at `MAX_PATCH`, 8 MiB, the line bound), so its work is bounded.
- **The path** shown is the block's `path`, as for a raw diff. The patch's own header only has to name one file.

The reducer reuses its diff memo with the patch text's digest (`agents-tool-content` decision 11). A refused or `Unavailable` patch becomes a text item, `[the change to PATH couldn't be shown]`, under the existing requirement that tool content Brindle doesn't show is named. It is never a `FileChange` with no hunks, which would read as "no changed lines".

`agents-acp-v2`'s decision 9 needs "a pure Git-patch parser" for v2's `diff { changes, patch }`. This is that parser.

- *Rejected:* rebuilding the old and new texts from the patch and running `diff::hunks`: the old text isn't sent, and the patch's hunks are already the change.

### 6. Permission presentation

`acp/v1/decode.rs`'s `permission_request` reads `_meta.jetbrains.air.permission` into `PermissionRequest.presentation: AirRecord<Presentation { title: String, description: Option<String> }>`, the title non-empty after cleaning, the description cut at `FIELD_LIMIT`.

- The entry's title is the record's title when read, else today's (the request's `toolCall.title`, else the call's entry's). Claude's record title is the call's title except for ExitPlanMode, whose approval reads `Ready to code?`.
- `Entry::Permission` gains `description: Option<String>`, omitted when unset.
- `defaultToNo` is read and not kept. Brindle already puts reject options first and pre-selects nothing, and a pending request never takes focus (`agent-zones`, "Permission rows" and the focus requirement). Every request already behaves as the flag asks, so a field for it would have no meaning Brindle uses (`types R12`).

The description sits before the call's summary in Confirmation's description slot (`agents-ui-reference-gaps` decision 2): the record's description, then ` · `, then the summary (`Reason: … · +12 −3`; open question 5, decided as recommended).

### 7. Failure records

**Entry.** `Entry::Failure(Failure)`:

```rust
struct Failure {
    incident: String,              // the agent's id, at most FIELD_LIMIT
    revision: u64,                 // positive
    category: FailureCategory,     // Service | Limit | Request | Connection | Unknown
    severity: Severity,            // Warning | Error
    title: String,                 // at most FIELD_LIMIT
    details: Option<String>,       // at most FIELD_LIMIT, as `reason`
    reason: Option<String>,        // kept for the dump, not drawn
    actions: Vec<FailureAction>,   // Retry | Login | NewSession; unknown and repeated left out, agent's order
}
```

A record missing a required field, with a revision that isn't a positive integer, or an unknown severity, is `Unread`. An unknown category is `Unknown`.

Every text field is cut at `FIELD_LIMIT` (task 2.3; the title was first set at `ENTRY_LIMIT`), so a failure's `Added` or `Revised` is one event within `MAX_EVENT` (`acp/limits.rs`'s `FAILURE_EVENT`): a failure is never streamed, as a text entry is.

**Identity and revisions.** A record whose `incident` no entry in the log holds adds a new entry at the stream position. One whose incident an entry holds with a lower revision emits `Event::Revised { id, failure }`, which replaces that entry's record in place. A same or lower revision is ignored. The reducer finds the entry by scanning the log from its end (bounded by the log, as `self.tool(id)` does), so it keeps no map and the checkpoint gains nothing. A record whose earlier entry was trimmed from the log adds a new one. The fold refuses `Revised` on an entry that isn't a failure, or with a revision not above the entry's, with a `FoldError` (never a panic).

**Where records arrive.**
- `session_info_update._meta.jetbrains.air.sessionFailure`: session-scoped incidents, warnings, retries and replayed failures. Read and taken out of the update before what's left is kept (decision 12).
- The prompt's answer, `_meta.jetbrains.air.sessionFailure`, with `stopReason: end_turn`: a turn-ending failure. `Dialect::prompt_result` returns `Answered { stop, failure: AirRecord<Failure> }`. The reducer adds or revises the entry, then ends the turn:
  - an `Error` record → `Ending::Failed(title)`, so the turn is `Failed` and a waiting prompt is held as `HoldReason::Failed`, exactly as a JSON-RPC error does today;
  - a `Warning` record → `Ending::Stop(EndTurn)`;
  - an `Unread` record → `Ending::Failed("the agent reported a failure Brindle couldn't read")`, so a waiting prompt is never sent after a failure Brindle couldn't read.

  Without the first rule, a rate-limited turn would end `end_turn` and the waiting prompt would go straight to a limited agent. That would be a regression against today's JSON-RPC error.
- Records in a muted replay are counted, not applied, as every replayed update is: the kept log already holds them.

**Shown.** The entry is drawn in the conversation as an Alert:
- `Error`: the destructive variant with `circle-alert`; `Warning`: the default variant with `triangle-alert`;
- the title as `AlertTitle`, the details as `AlertDescription`;
- the shown actions as `AlertAction` buttons, outline `sm`.

The category draws nothing; it is in the dump. A failure entry is not a notice, so `agents-transcript-verbosity`'s weights and `[agent] transcript` levels never hide it.

**Actions** (pure, `src/agent/model/failure.rs`, `shown_actions(entry, log, zone) -> Vec<ShownAction>`):
- Only the newest failure entry of the log offers actions, and only while no turn runs (idle, ended or failed) and the agent is ready. An older record keeps its text and offers nothing, since its retry would no longer be the person's last turn.
- `Retry` is offered when a user entry starts the turn the record belongs to (the last user entry before the record). Pressing it sends the client message `AGENT_RETRY { req, session, entry }` (decision 13): the server sends that entry's text and attachments again as a new prompt.
- `NewSession` is offered as `New conversation`, and runs what a stopped zone's New conversation button runs.
- `Login` is left out: Brindle can't start a login without the agent's demand, and claude-agent-acp ends sign-in failures with ACP's `authRequired`, which already demands one.
- A refused retry (the server says a turn runs, or the entry is gone) shows its reason on the notice line, as a refused prompt does.

These are the user's answer to open question 6 (decided as recommended, 2026-12-06).

- *Rejected:* a failure as an `Entry::Notice` with a level: a notice has no identity, no revision and no actions, and verbosity filters notices. *Rejected:* drawing the record above the conversation, where Brindle's other alerts sit: the doc's records are transcript entries, in order, which a later reader scrolls back to.

### 8. The predicted next prompt

claude-agent-acp sends the prediction in two forms, and both to an AIR client that also declares ACP's `session.promptSuggestions`, as Brindle does (decision 1; the user's answer to open question 8):

- **ACP's `prompt_suggestions_update`**, a session update holding `suggestions`, each a `prompt` of content blocks. The schema crate's type for it is behind `unstable_prompt_suggestions`, which Brindle doesn't enable, so `acp/v1/decode.rs` reads this update by hand from the notification's raw JSON before handing the rest to the schema crate. The prediction is the first suggestion whose text blocks, joined, aren't blank, cut at `MAX_SUGGESTION` (4 KiB); other blocks are skipped; an empty list clears. Any other shape (no `suggestions` array, a suggestion without a `prompt` array) is ignored as an update Brindle can't read, never a failure of the session (`railway R5`); a property test feeds the reader arbitrary JSON. The form is `forms::Update::Suggested { text: Option<String>, from: SuggestionForm::Standard }`.
- **AIR's `_meta.promptSuggestions`** on a `session_info_update` (`{suggestions: [{text}]}`, a root `_meta` key, not in the AIR namespace), read by `acp/air.rs`'s `prompt_suggestion(meta) -> AirRecord<Option<String>>` with the same first-non-blank rule and bound, `from: SuggestionForm::Meta`. It is always taken out of the update before what's left is kept (decision 12).

**One prediction, the standard form preferred.** The reducer's session state notes once a `prompt_suggestions_update` has arrived (`standard_seen`); from then on the `_meta` form is ignored. Before that (an adapter that sends only the `_meta` form), the `_meta` form sets the prediction. Either sets the one `suggestion`, and `Event::Suggested` is emitted only when the text changes, so the same prediction in both forms shows once. `standard_seen` isn't checkpointed: after a core restart, a `_meta` form read before the next standard update carries the same text as it, so nothing shows twice.

- The transcript holds `suggestion: Option<String>`, set by `Event::Suggested { text }` (omitted text clears). A page and a replay carry it after the window, so an attaching client shows it.
- The reducer clears it when it sends a prompt (`send_prompt`), and ignores a prediction in either form that arrives while a turn it sent is live. The adapter drops those too (ACP's own rule for the standard form), and the next prompt makes them stale.

**Shown** as AI Elements' Suggestion (https://ui.shadcn.com/docs/ai-elements/radix/suggestion; the user's answer to open question 1): a row above the prompt input holding one `Button variant=outline size=sm` whose label is the prediction, on one line (each run of line breaks a space), the row scrolling sideways when the button doesn't fit, as the reference's does. `brindle-ui` gains the row as `Suggestions` (`ui/src/components/suggestion.rs`, `//! Follows:` that URL).

- **When** (pure, `src/agent/model/suggestion.rs`): `shown_suggestion(turn, agent, slot, setting, suggestion) -> Option<&str>` is the suggestion while no turn is working, blocked or cancelling, the agent is ready, the slot holds no prompt, and `[agent] prompt_suggestions` is on. Whether the input holds a draft doesn't matter.
- **A press** sends the prediction, whole and as it is (the reference sends the label unchanged), as a prompt through the zone's submit path, with no attachments. The prompt input's draft and its attachments stay as they are. The server clears the prediction when it sends the prompt, so the button goes.
- **The keyboard.** The button is a keyboard stop, as the reference's Button is: G9 keeps conversation lines and footer items out of Tab because a conversation holds many, and this is one control that sends a prompt, like the reason line's action (G2). It sits on the zone's keyboard path right after the prompt input, before the queue row's buttons; enter, space or a primary press sends. Tab from the input reaches it, and the input's placeholder stays `Message the agent`.
- **The dump** prints `--- suggestion "TEXT"` after the `--- prompt` line while the button shows.

G20 is no longer a gap: the Suggestion is the reference's own form.

- *Rejected (user, 2026-12-06):* the prediction as the empty input's gray placeholder, Tab filling the input with it and sending nothing (the recommended G20).
- *Rejected (user, 2026-12-06):* reading only the `_meta` form, with `session.promptSuggestions` not declared until ACP stabilises it.

**The off switch (user, 2026-12-06, open question 7).** Each prediction costs one more Claude request per turn, so `[agent] prompt_suggestions` (a bool, default `true`) turns it off. It is read as the other `[agent]` keys are, into a closed `Suggestions { On, Off }`. `SPAWN_AGENT` and the continue requests carry it as an optional field, omitted when `On`. That's additive within the unreleased client protocol 4, and an older core ignores it and keeps predicting. With `Off`, the server adds `_meta.claudeCode.options.promptSuggestions: false` to `session/new`, `session/load` and `session/resume`, so Claude is never asked. It also keeps neither form of a prediction that still arrives (no `Suggested` event). The `initialize` declaration is unchanged (decision 1 doesn't depend on settings). Brindle draws no suggestion button either. A changed setting stops the drawing in open zones at once. The agent's own setting changes with the next session, because ACP has no way to change it in a running session. The dump's `--- agent` line gains ` suggestions=off` when off.

**Codex's own switch (user, 2026-12-08).** Codex doesn't read Claude's request option; it turns predictions off with the environment variable `CODEX_ACP_PROMPT_SUGGESTIONS` at its start. The config keeps whether the key was written (`AgentConfig.prompt_suggestions: Option<Suggestions>`, read through `suggestions()`), and only a written value is mirrored into the agent's environment, `true` or `false`, when Brindle builds a start or a restart (`AgentSpawnRequest::suggesting`), unless the profile's `env` sets the variable itself. With the key absent, Brindle adds nothing and Codex keeps its own default. The default config leaves the key commented out, so a new config doesn't count as written. *Rejected (user):* setting it only when off, and never setting it.

### 9. Presentation hints

- **Tool hints.** `Entry::Tool` gains `hint: Option<ToolHint>`, a closed enum, since a call is at most one of these:

  ```rust
  enum ToolHint {
      Command { description: String },      // commandTitle
      Mcp { server: String, tool: String }, // mcp
      Skill { name: String, path: Option<String> },
  }
  ```

  Read from `tool_call` and `tool_call_update`. An update without the key keeps the hint (A2). `Event::ToolChanged` gains an optional `hint`. On the line:
  - an MCP call's icon is lucide `plug`, a skill's `sparkles` (the Tool pattern's icon is the owner's);
  - a command's `commandTitle` is the line's title (`Run the tests`), its description the call's summary alone (`exit 0`), and the command itself, the call's own title, moves to the tool call sheet's header, where `agents-ui-reference-gaps` decision 5 already puts the call's title, `font-mono` for an `execute` call (the user's answer to open question 4). Without a `commandTitle`, the line's title stays the command. Both are the agent's text, so `agents-ui-reference-gaps` decision 2's constraint (the title is the agent's, never Brindle's verb) holds. Pure: `tool::line_title(entry)`;
  - the dump's tool line gains ` hint=command|mcp|skill`, and for a command hint ` command-title="…"`; its TITLE stays the call's own title, the command, since the dump describes state;
  - *Rejected (user, 2026-12-06):* the description before the summary (`Run the tests · exit 0`) with the title staying the command.
- **Mode kind.** `OptionChoice.mode: Option<ModeKind>` (`Standard`, `Plan`, `AutoReview`, `FullAccess`), from `_meta.jetbrains.air.kind` on a mode config option's value or a v1 session mode. Approved gap **G22** (the user's answer to open question 3, as recommended): while the current mode's kind is `FullAccess`, the mode button's value is drawn in the destructive colour, as the approved destructive tone of a pending permission is (`FooterItem::Select`'s value tone in `brindle-ui`, a Brindle addition listed in `ui/README.md`). The label stays muted. It is dumped as ` mode=full_access` on the choice. *Rejected:* drawing nothing.
- **Skills among slash commands.** `SlashCommand.skill: Option<SkillMark { path: String }>`, from an available command's `_meta.jetbrains.air` `kind: "skill"` with `skillPath`. The completion list groups its rows under `Commands` and `Skills` headings when both are present, as Command's `CommandGroup` does (`ui-components`, "Prompt input suggestion groups"). The dump's `--- commands` line gains ` skills=N`.
- `subagent` is left to `agents-air-background-work`.

### 10. The end of a load's replay

A `session_info_update` whose AIR namespace holds `loadReplayEnd: true`, while the session is `Phase::Loading`, sets the phase's new `end: ReplayEnd { Open, Seen }` to `Seen`. From then until the load's answer, updates are applied as live ones, not counted as a muted replay or taken as replayed history. claude-agent-acp can send commands, options and a title between the two. The muted count stops at the end (its notice says the number replayed). Outside `Loading`, the key is ignored. The flag is checkpointed with the phase (`checkpoint/state.rs`): a core restart during a load re-sends the continue as today, which replays again from `Open`.

- *Rejected:* ending the `Loading` phase at the replay's end: the load can still fail after it, and its answer stays authoritative.

### 11. Compaction

With `session.compaction`, claude-agent-acp sends `compaction_update {compactionId, status, summary?, error?, _meta}` and `compaction_summary_chunk {compactionId, content}`.

**Entry.** `Entry::Compaction`:

```rust
Compaction {
    compaction: String,                  // the agent's id
    status: CompactionStatus,            // InProgress | Completed | Failed | Cancelled | Other { name }
    facts: CompactionFacts,              // trigger, before, after, took_ms (each optional)
    error: Option<String>,
    summary: String,                     // grown by Appended
}
enum CompactionTrigger { Manual, Automatic, Idle, Other { name } }
```

- **The first update** (or chunk) of an id adds the entry at the stream position.
- **Later updates** emit `Event::Compacted { id, status, facts, error, clear_summary }`.
- **The summary.** A chunk's text (a text block; another block is its placeholder) is appended with `Appended`. A complete `summary` replacement clears the summary (`clear_summary`) and appends its text. The summary is bounded at `ENTRY_LIMIT`, as a text entry is.
- **The facts** come from `_meta.jetbrains.air.contextCompaction` (decision 3). `error` comes from the standard field. The entry is found by scanning the log for its id, as a failure is.

An agent that sends the synthetic tool call instead (one that ignores `session.compaction`) stays a tool call, as today.

**Shown.** A Marker of the separator variant (Chat's Marker, as Checkpoint uses it):
- `Compacting conversation…` with the spinner and shimmer while `InProgress`;
- `Conversation compacted · 180k → 42k tokens · 5.3 s` once `Completed`, each fact left out when unknown, and `automatic` or `idle` after `compacted` when the trigger says so;
- `Compaction failed: ERROR` with the destructive tone when `Failed`;
- `Compaction cancelled` when `Cancelled`.

With a summary, the marker's text is a press target (`Marker::on_press`, approved G4) opening the summary in the zone's Sheet. `ZoneSheet` (`agents-ui-reference-gaps`) gains `Compaction { entry }`. The token counts are formatted by the context badge's own rule. The dump prints `--- entry N compaction status=… [trigger=…] [before=N after=N took=MS] [error="…"] summary=BYTES`.

- *Rejected:* keeping the compaction a tool call and reading only its AIR facts: the user asked for `session.compaction`, and ACP's form keeps the summary as text rather than a tool's content.

### 12. What the server keeps of `session_info_update`

The keys the reducer reads (`_meta.promptSuggestions`, and `sessionFailure` and `loadReplayEnd` in the AIR namespace) are taken out before the rest is kept (decision 14 of `agents-session-info` still keeps every other key). Within `_meta.jetbrains`, `air`'s own keys merge one by one, so an update naming only one AIR key keeps the others kept earlier (for example a `goal` or `archived` that `agents-air-background-work` or `agents-air-session-management` reads later). An `air` object left holding only `version` is dropped, so the kept details never flip between records. The `agent-sessions` requirement "Keys the server reads aren't kept twice" states the exception to "The server keeps everything the agent says of its session", which stays as it is.

### 13. `AGENT_RETRY` (decision 7's Retry)

`AGENT_RETRY { req, session, entry }` (client → core, protocol 4) asks the server to send user entry `entry`'s text and attachments again as a new prompt.
- **Refused** with an error when the entry isn't a user entry the log holds, when a turn runs, when the slot holds a prompt, or when the agent isn't ready, each saying why.
- **Accepted:** the reducer adds a new user entry with that text and those attachments and sends it through `send_prompt`. The attachments are the kept files the entry names. `attach::parts` builds parts from them at send time, so a link or an upload is sent as it was.

The kept files stay as long as an entry refers to them (`Kept text is removed when nothing refers to it`), and the new entry is one more reference.

- *Rejected:* the client sending the entry's text as an ordinary `AGENT_PROMPT`: a prompt names attachments by upload or link, so a retried prompt would lose its uploaded text and images.

### 14. Wire and state (`process R4`–`R6`, `R15`; `R1`–`R3`, `R12`)

Client protocol 4 and its transcript are unreleased (`v0.3.0` predates them; `brindle-transcript`'s crate doc: "until then the `agents-*` changes amend them in place"). This change amends them in place:
- two entry kinds (`failure`, `compaction`);
- three events (`revised`, `compacted`, `suggested`);
- optional fields, omitted when unset: `description` on `permission`, `hint` on `tool` and `tool_changed`, `recommended` and `default` (`agents-ui-reference-gaps`') on options, `efforts` and `mode` on choices, `skill` on commands;
- one client message, `AGENT_RETRY`.

Each gets a new fixture under `transcript/tests/fixtures/v4/` or `remote-protocol`'s client fixtures, a fuzz case and fold or codec tests. Every existing fixture stays byte for byte. No negotiation changes, and Brindle and the core are always the same build's (per-build copies).

`acp/limits.rs` gains rows: a failure entry (`ENTRY_LIMIT` for its title, `FIELD_LIMIT` for its other strings, its `Revised` within `MAX_EVENT`), a compaction entry (as a text entry, and `Compacted` within `MAX_EVENT`), `MAX_SUGGESTION`, a hint's strings at `FIELD_LIMIT`, efforts at `MAX_CHOICES` × `FIELD_LIMIT`, and a patch at `MAX_PATCH`.

- **A core restart** restores entries, the suggestion and the options from the checkpoint, since they are transcript state, and the replay-end flag with the `Loading` phase.
- **A Brindle crash** re-attaches and gets them in the page.
- **An upgrade** moves the log as today. An unreleased checkpoint format has no older reader to keep.

The ACP side (the agent's lines) is read leniently by design: a record of another version is ignored, so a newer adapter's AIR v2 never breaks a session.

### 15. ACP v2 (`agents-acp-v2`)

The doc says claude-agent-acp's v2 core serves an AIR client `recommendedValue`, `reasoningEfforts`, permission presentation, the predicted prompt (the `_meta` form, and v2's `prompt_suggestions_update` to a client declaring `session.promptSuggestions`, which v2's decoder reads by hand as v1's does) and `loadReplayEnd` (right after v2's `replay_complete`). It also lists `knownModels` and `agentFileChangeReport`, which are out of scope here. It serves no `diffPatch`, `contextCompaction` or `sessionFailure`, since v2's own patches, compaction and turn failures cover them, and not the tool call contract yet, so no tool hints on v2.

`acp/air.rs` and `acp/patch.rs` name no version, so `agents-acp-v2`'s decoder calls them for the first group, and maps v2's own compaction, turn errors and diff patches onto `Entry::Compaction`, `Entry::Failure` and `patch::file_change`. That change's design should say so (task 8.3). Nothing here is gated on the version: the declaration goes in v1's `initialize`, and v2's will carry the same.

## Design system

Reference URLs are at the pinned commit (`ui/README.md`, "Reference"); "follows" means no difference.

| Part | Follows | Difference | Kind |
| --- | --- | --- | --- |
| Failure record, error | Alert (https://ui.shadcn.com/docs/components/radix/alert), destructive: icon, `AlertTitle`, `AlertDescription` | in the conversation's flow; the title wraps | follows; constraint already listed (Alert's title wraps, `ui/README.md`) |
| Failure record, warning | Alert, default variant, `triangle-alert` | — | follows |
| Failure actions | Alert's `AlertAction` holding Buttons (https://ui.shadcn.com/docs/components/radix/button), outline `sm` | `brindle-ui`'s Alert gains the slot the reference has | follows |
| Compaction line | Marker, separator variant (https://ui.shadcn.com/docs/components/radix/marker), as Checkpoint uses it (https://ui.shadcn.com/docs/ai-elements/radix/checkpoint) | spinner and shimmer while running; the destructive tone when failed; its text a press target | follows; approved gaps G4 (`Marker::destructive`, `Marker::on_press`) |
| Compaction summary | Sheet (https://ui.shadcn.com/docs/components/radix/sheet), as the tool call sheet (`agents-ui-reference-gaps` decision 5) | over the zone, not the window | approved (G15) |
| Predicted prompt | Suggestion (https://ui.shadcn.com/docs/ai-elements/radix/suggestion): a row above the Prompt Input of `Button variant=outline size=sm` (`shrink-0`), one press sending its label, the row scrolling sideways | one button (the agent predicts one prompt); a label's line breaks read as spaces; no `scroll-fade-x` | follows (the user's answer to open question 1, 2026-12-06; no longer gap G20); constraint: `brindle-ui` has no scroll fade, as `agents-ui-reference-gaps` leaves Message Scroller's `scroll-fade-b` out |
| Suggestion as a keyboard stop | Button (https://ui.shadcn.com/docs/components/radix/button): a focusable control | — | follows (not one of G9's exceptions) |
| Permission title and description | Confirmation (https://ui.shadcn.com/docs/ai-elements/radix/confirmation): the Item's title and description | the description joins the record's reason and the call's summary | follows; `Reason: … · summary` (open question 5, decided 2026-12-06) |
| Diff from a patch | Diff and Code Block line variants, as today | — | follows (unchanged parts) |
| A change that couldn't be shown | a tool content text item, as other content Brindle doesn't show | — | follows (unchanged part) |
| Recommended model or effort | Model Selector (https://ui.shadcn.com/docs/ai-elements/radix/model-selector): `DropdownMenuRadioItem`; the mark in `DropdownMenuShortcut`'s place and look (https://ui.shadcn.com/docs/components/radix/dropdown-menu) | a muted `Recommended` after the recommended item's name (`MenuItem::mark`); the reference has no recommended mark | Brindle addition **G21** (the user's answer to open question 2, 2026-12-06), listed in `ui/README.md`'s Brindle additions |
| Option values without `Default` | Model Selector button reading the value | — | follows (the agent sends concrete values) |
| Bash description on its line | Tool line (https://ui.shadcn.com/docs/ai-elements/radix/tool), Trace line's title (https://ui.shadcn.com/docs/components/radix/trace); the command in the tool call Sheet's header (`font-mono`, as the reference's path) | — | follows (open question 4, decided 2026-12-06) |
| MCP and skill icons | Tool line icon (the owner's lucide icon) | — | follows |
| Skills in the slash list | Command (https://ui.shadcn.com/docs/components/radix/command), `CommandGroup` headings | groups in the prompt input's suggestion popover | follows |
| Full access mode | Model Selector button | the value in the destructive colour (`FooterItem::Select`'s value tone) | approved gap **G22** (open question 3, decided 2026-12-06); the tone a Brindle addition listed in `ui/README.md` |

Brindle additions: `MenuItem::mark` (G21) and the footer item's value tone (G22). `plug` and `sparkles` are lucide icons. `Alert`'s action slot is the reference's `AlertAction`, and `Suggestions` the reference's Suggestion.

## Open questions (the user's)

The user accepted (2026-12-06) the side effects of declaring AIR set out in decision 2: failure records ending a turn as decision 7 handles them, the `medium` effort and the `default` starting value (decision 4), the subagent text (A5), and plans per review (A8). Every question below is answered; the approved gaps and additions (G21, G22) are built in the forms recorded.

1. **The predicted prompt's form (G20).** **Decided (user, 2026-12-06):** the alternative, AI Elements' Suggestion: an outline `sm` button above the prompt input that sends the prediction as a prompt in one press, while no turn runs, a keyboard stop after the prompt input (decision 8). G20 is no longer a gap. `[agent] prompt_suggestions` still turns it off: with it off, no button shows. *Rejected:* the recommended gray placeholder with Tab filling the input.
2. **A recommended mark in the option menus (G21).** **Decided (user, 2026-12-06):** the alternative, a muted `Recommended` after the item's name, where `DropdownMenuShortcut` sits: a Brindle addition, listed in the Design system table (decision 4). *Rejected:* the recommended no mark, the recommendation in the dump alone.
3. **Full access mode (G22).** **Decided (user, 2026-12-06):** as recommended, the mode button's value in the destructive colour while the mode's kind is `full_access`, matching the approved tone of a pending permission (decision 9). *Rejected:* draw nothing.
4. **A command's description.** **Decided (user, 2026-12-06):** the alternative: Bash's `commandTitle` becomes the tool line's title, and the command moves to the tool call sheet's header (`agents-ui-reference-gaps` decision 5); without a `commandTitle` the title stays the command (decision 9). *Rejected:* the recommended description before the summary (`Run the tests · exit 0`), the title staying the command.
5. **A permission's reason beside the call's summary.** **Decided (user, 2026-12-06):** as recommended, `Reason: … · +12 −3`, the record's description first (decision 6). *Rejected:* the record's description alone, the summary dropped while it shows.
6. **Failure actions.** **Decided (user, 2026-12-06):** as recommended, Retry (`AGENT_RETRY`) and New conversation, on the newest record only, while no turn runs; Login never offered (decision 7). *Rejected:* Retry only, New conversation left to the zone's existing button.
7. **The predicted prompt's cost.** **Decided (user, 2026-12-06):** add the off switch in this change, `[agent] prompt_suggestions`, defaulting to on (decision 8).
8. **ACP's `session.promptSuggestions`.** **Decided (user, 2026-12-06):** the alternative: declare `clientCapabilities.session.promptSuggestions`, read the standard `prompt_suggestions_update` by hand from the raw JSON in `acp/v1/decode.rs` (its schema type is behind an unstable feature Brindle doesn't enable), tolerant of any shape (`railway R5`), and prefer it over the `_meta.promptSuggestions` form; claude-agent-acp sends both to an AIR client declaring the capability, and one prediction shows. With `[agent] prompt_suggestions` off, the server still sends `_meta.claudeCode.options.promptSuggestions: false` and keeps neither form (decisions 1 and 8). *Rejected:* the recommended not declaring it until ACP stabilises it, AIR's `_meta` form alone giving the prediction.
9. **A subagent's streamed text (A5).** **Decided (user, 2026-12-06):** accept it. Keeping the subagent's text apart from the root conversation is what the user expects. Was *Recommended:* accept its loss from the root conversation, since the report stays in the tool call, and leave subagents to `agents-air-background-work`. *Alternative:* send `_meta.claudeCode.options.forwardSubagentText: true` on `session/new` to keep the flat text.
10. **Approved plans per review (A8).** **Decided (user, 2026-12-06):** as recommended. Was *Recommended:* wait for the capture (task 1.1). If reviews pile up above the prompt, a follow-up dismisses a `plan-mode:` plan once a later one is approved. *Alternative:* add that rule now.
11. **`agents-ui-reference-gaps` decision 7's wording.** **Decided (user, 2026-12-06):** as recommended: that change's decision 7 and task 2.5 now say that with `recommendedValue` claude-agent-acp removes Claude's `default` rows, so there is nothing to resolve, that this change fills `OptionDefault` only from a model choice's `reasoningEfforts` when an effort `default` row remains (decision 4), and that it adds `SessionOption.recommended`. The amendment was made on 2026-12-06 (task 8.1). *Rejected:* leaving it, noting the difference here only.

## Captures (task 1.1, 2026-12-08)

`scripts/capture-air.py` against claude-agent-acp 0.115.1 on Windows, with this change's declaration and (`-old-`) with today's: `remote-agent/tests/fixtures/acp/claude-agent-acp-0.115.1-air-{edit-write,plan,mcp-skill,bash,compact,options,suggestion}.log` and their `-old-` twins. `limit` and `load` weren't run (the account wasn't at its limit), so no `sessionFailure` record and no `loadReplayEnd` was captured: their readers and tests follow the AIR doc's shapes. The `-old-` runs carry no AIR key anywhere.

What arrived with the declaration:
- **`diffPatch`** on a `diff` content item's `_meta.jetbrains.air`: `{version: 1, format: "git_patch", text}`, the text a `diff --git` patch whose paths are the file's absolute path (`a/C:/Users/…`), `/dev/null` for a new file. Only the two Writes of new files carried one; the run's two Edits came as standard diffs with their texts, so a client meets both forms in one session. The reader also requires `format` to be `git_patch` (another format is `Unread`).
- **Permission presentation** on `session/request_permission`'s own `_meta.jetbrains.air.permission` (not the tool call's): `{version: 1, title}`; ExitPlanMode's request is titled `Approve Plan` and its record `Ready to code?`. No description arrived in these runs, and no `defaultToNo`.
- **A1:** the plan run's Edit permission's `toolCall` held only `toolCallId`, `title` and `rawInput`, no `content`, as decision 2 says. In the edit-write run every Edit and Write ran without asking (the account's own permission settings), so no Write permission was captured.
- **A8:** one review was approved, giving one `plan_update` with `planId` `plan-mode:<tool call id>`; reviews piling up wasn't seen (open question 10's follow-up stays conditional).
- **Hints:** a Bash call's `commandTitle` comes on a `tool_call_update` (the first `tool_call` is titled `Terminal` with no hint), so A2's "absent keeps" matters; an MCP call's `mcp: {server, tool}` on its `tool_call` beside the top-level `is_mcp_tool_call`; a Skill call's `skill: {name, path}`.
- **Compaction:** `compaction_update` `in_progress` (its `contextCompaction` record holding only `version`), then `completed` with the whole `summary` as content blocks, then a second `completed` with no summary and the facts (`trigger: "manual"`, `preTokens`, `postTokens`, `durationMs`). An update without `summary` keeps the summary; facts merge field by field.
- **Options:** the model option names `recommendedValue: "opus"` and lists no `default` model; modes carry `_meta.jetbrains.air.kind: "standard"`. Without AIR, the list still has `Default (recommended)`.
- **The predicted prompt:** in two turns no prediction arrived in either form (no `prompt_suggestions_update`, no `_meta.promptSuggestions`). The adapter skips predictions in some states (decision 8's risks), and the account may have them off. The readers follow the doc's and ACP's shapes; the real check is task 7.2's.

### The other agents with this declaration (2026-12-08)

The same scenarios (edit-write, bash, compact, suggestion, options) against codex-acp 2.13.0, Copilot 1.0.122, and Antigravity 1.5.20, each with this change's declaration and (`-old-`) with today's: `remote-agent/tests/fixtures/acp/{codex-acp-2.13.0,copilot-1.0.122,antigravity-1.5.20}-air[-old]-*.log`. Every one initializes and runs its turns as before, and all 30 replay through the reducer with no fault (`every_other_agents_air_capture_replays`).

- **Copilot and Antigravity** send none of the new forms with either declaration: no `compaction_update`, no prediction in either form, no `jetbrains` key. Copilot answers `/compact` with a plain reply; Antigravity ends the turn with no text.
- **codex-acp implements AIR too**, contrary to this design's earlier assumption that only claude-agent-acp reads `_meta.jetbrains`. With the declaration it sends:
  - `compaction_update` (`in_progress`, then `completed`) for `/compact`, which becomes a compaction entry where without it was a tool call; no `compaction_summary_chunk`;
  - the predicted prompt only as `_meta.promptSuggestions` on `session_info_update` (never `prompt_suggestions_update`), cleared to `[]` between turns. Decision 8's "`_meta` form until a standard one is seen" is what shows it;
  - `diffPatch` on its edits, `recommendedValue` and `reasoningEfforts` on its options, a mode's `kind`, and a command's `skillPath`, all read as for Claude;
  - keys this change doesn't read and ignores: `phase` (`commentary` or `final`) on every agent message chunk, `goal` (`actions`, `controlMethod`), and `commandAction` (`configId`, `kind`, `presentation`, `resetValue`, `value`) on available commands. `phase` would let Brindle tell Codex's running commentary from its final answer; that and the others are follow-ups, not this change.
- The `-old-` runs of all three match the earlier captures' kinds of update.

So the risk below ("Declaring AIR changes what other agents get") is real for Codex, and the change is what Codex users get as well: compaction markers, the predicted prompt, Git-patch diffs, and recommended options.

### A real Claude zone on Windows (task 7.2, 2026-12-08)

The brindle-windows session ran claude-agent-acp in a throwaway instance at `ae60b6c1`, driven by the debug hooks alone, with an ACP trace and dumps kept on that machine.

- **Model and effort:** passed. The model option read `sonnet` with `opus` recommended, never `Default`; effort read `medium`, recommended `medium`. Claude answers `/status` with "isn't available in this environment", so the effort wasn't compared with Claude's own report.
- **Edit and Write, approved:** passed. Both carried AIR Git patches: an Edit's first update is a standard diff and a later one the patch, and a Write's permission request carries it. Unlike the task 1.1 captures, where only Writes did.
- **A permission's reason:** passed for Bash (`Reason: This command requires approval`). Edit and Write requests had a title only.
- **`/compact`:** passed: in progress, completed with the summary, then a second completed with the facts (manual, tokens before and after, the time). The dump showed the summary alone after the first and the trigger, counts and time after the second. The running state was seen in the trace only.
- **The predicted prompt:** not seen in seven turns with `prompt_suggestions` on, as in task 1.1. Covered by the fake agent's and the real core's tests only; the button stays on the manual list.
- **A described Bash call:** passed in the model: the call's title `Terminal`, then a `commandTitle` (`List files in current directory, one per line`), and the dump's `command-title` with the command `ls -1A`. The dump can't show which the line draws; the view test `a_described_commands_line_reads_its_description_and_its_sheet_the_command` does, and the look is on the manual list. Only one of the runs had a description.
- **A continue:** passed. The replay gave every entry once, with one compaction (no trigger or counts, which aren't replayed) and no prediction; permission rows and the `/compact` prompt aren't replayed.
- **Seen on the way, outside this change:** `-d C:/tmp/air7/proj` (forward slashes) found no earlier conversation while `session/list` listed them, and `-d C:\tmp\air7\proj` worked. Typing `/compact` opens the command list, so enter is pressed twice.

## Risks / Trade-offs

- [The doc is experimental and describes one adapter; a key can move or change shape] → every record is versioned and read leniently, falls back to the standard field, and is pinned by captures from a named adapter version (task 1.1); a capture of a newer version that differs is a reviewable decoder change.
- [Declaring AIR changes what other agents get] → claude-agent-acp and codex-acp 2.13.0 read `_meta.jetbrains` (see "The other agents with this declaration"); Copilot and Antigravity ignore it, as ACP requires of unknown `_meta`. Codex's AIR traffic replays through the reducer with no fault, and the real-core tests run Codex's and Copilot's older recorded traffic unchanged (task 6.1).
- [A failure record ends a turn as `end_turn`, so a decoder that missed the record would send a waiting prompt into a limit] → an unreadable record fails the turn (decision 7). A reducer test feeds the rate-limit capture with a waiting prompt.
- [`recommendedValue` makes Claude run at `medium` effort where the SDK chose before] → it is what the selector shows. The manual check (task 7.2) confirms the effort in Claude's own `/status`.
- [A starting value `default` in a profile no longer names a choice] → decision 4's rule treats it as met. Other values are reported as today.
- [A patch parser bug shows a wrong diff] → the parser refuses rather than guesses (counts must agree), property tests check that applying the parsed hunks to the old text gives the new, and the captures' patches are compared with `diff::hunks` of the same texts.
- [Reviews pile up as plans (A8)] → captured first; open question 10.
- [`prompt_suggestions_update` is unstable in ACP, read by hand, and may change shape before it stabilises] → the reader ignores any shape it doesn't expect, and the `_meta` form still sets the prediction until a standard update is read; when the schema crate stabilises the type, the hand reader is replaced by it in one place (`acp/v1/decode.rs`).
- [The predicted prompt costs a request per turn] → open question 7; the adapter skips it on a session's first turn, after errors, in plan mode and at the usage limit.
- [Brindle drops the interleaved subagent text (A5)] → open question 9.

## Migration Plan

1. The user answered open questions 1 to 11 by 2026-12-06. This change, and `agents-ui-reference-gaps` for question 11, were updated to match.
2. `agents-ui-reference-gaps` lands first (its `OptionDefault`, `ZoneSheet`, the tool call sheet's header and Confirmation's place).
3. Task groups 1 to 6 build in order; none waits on an answer.
4. Nothing persisted outside the unreleased protocol changes, so a rollback is a revert. An agent session started by the reverted core loses nothing: the records already folded into its log are entries an older build of the same unreleased protocol never had to read.
