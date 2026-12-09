# Spec Delta

## ADDED Requirements

### Requirement: The server declares AIR and compaction
In every agent session's `initialize`, whatever its profile, agent or predicted prompt setting, the server SHALL declare AIR in `clientCapabilities._meta.jetbrains.air` at `version` 1 with exactly the capabilities `diffPatch`, `sessionFailure`, `recommendedValue` and `loadReplayEnd`, and SHALL declare `clientCapabilities.session.compaction` and `clientCapabilities.session.promptSuggestions`. The rest of `initialize` SHALL be as without them.

#### Scenario: Initialize
- **WHEN** a client starts an agent session running the fake ACP agent
- **THEN** the agent receives `initialize` with `session.compaction`, `session.promptSuggestions` and `_meta.jetbrains.air` holding `version` 1 and the capabilities `diffPatch`, `sessionFailure`, `recommendedValue` and `loadReplayEnd`, beside the capabilities it had before

#### Scenario: Every profile declares AIR
- **WHEN** two agent sessions start with different profiles and agents
- **THEN** each agent receives the same AIR declaration in its `initialize`

### Requirement: Keys the server reads aren't kept twice
Of a `session_info_update`, the keys the server reads into the log (a predicted prompt, a failure record and the end of a load's replay) SHALL NOT also be kept with the conversation's other keys. Within the AIR namespace, each key SHALL replace only its own kept value, so an update naming one AIR key keeps the others, and a namespace left with nothing but its version SHALL NOT be kept.

#### Scenario: A read key isn't kept twice
- **WHEN** the agent sends `session_info_update` with only `_meta.promptSuggestions` `{"suggestions": [{"text": "Run the tests"}]}`, and no `prompt_suggestions_update` came before it
- **THEN** the log holds the predicted prompt `Run the tests`, and the conversation's kept keys are unchanged

#### Scenario: AIR keys merge one by one
- **WHEN** the agent sends `session_info_update` with `_meta.jetbrains.air` `{"version": 1, "goal": {"objective": "Ship"}}`, then one with `_meta.jetbrains.air` `{"version": 1, "loadReplayEnd": true}`
- **THEN** the conversation still keeps the goal, and keeps no `loadReplayEnd`

### Requirement: AIR records fall back to the standard fields
The server SHALL read an AIR record only when the namespace's `version` is 1 and, for a record with its own `version`, that is 1 too. A record of another version, or one it can't read, SHALL be ignored, and the message SHALL be read from its standard ACP fields as if the record were absent. Unknown keys SHALL be ignored. No record SHALL fail the message that carries it or the session.

#### Scenario: A newer version
- **WHEN** the agent asks permission with `_meta.jetbrains.air` `{"version": 2, "permission": {"version": 2, "title": "Run it?"}}` for tool call `npm test`
- **THEN** the permission request's title is `npm test`, and it has no description

#### Scenario: A malformed record
- **WHEN** the agent asks permission with a `permission` record whose `title` is a number
- **THEN** the request is added with the tool call's title, as without the record

#### Scenario: Unknown keys
- **WHEN** a config option's AIR namespace holds `recommendedValue` `sonnet` and an unknown key `badge`
- **THEN** the option keeps `sonnet` as its recommendation, and nothing else changes

### Requirement: Declaring AIR loses no tool content
Where an agent sends an AIR client less than a plain client (a permission request's tool call without its content, locations or full raw input; a tool call update without the `_meta` keys that didn't change; a raw input sent only once complete), the server SHALL keep what the tool call's entry already holds, so the entry holds the same content as it would without AIR.

#### Scenario: A trimmed permission request
- **WHEN** tool call `call_1` `Edit a.rs` carries a diff of `a.rs`, and the agent asks permission for `call_1` with only its id, title and a raw input without `old_string` and `new_string`
- **THEN** the entry for `call_1` keeps its diff, and its raw input is the request's

#### Scenario: A hint left out of an update
- **WHEN** a command's tool call carries a description hint, and a later update of it has a `_meta` without that hint
- **THEN** the entry keeps the hint

### Requirement: Hunks are read from a Git patch
When a `diff` item carries an AIR `diffPatch` record, the server SHALL read the file change from its Git patch and SHALL NOT read the item's old and new text fields. A patch whose old side is `/dev/null` SHALL be an add. The hunks SHALL be the patch's own, bounded as computed hunks are, and the change SHALL be shown at the item's path.

#### Scenario: One line changed
- **WHEN** the agent reports a diff of `/p/a.rs` with `oldText` null, `newText` empty and a patch whose hunk `@@ -3,3 +3,3 @@` replaces `old();` with `new();` between context lines
- **THEN** the entry holds one file change, `modify` `/p/a.rs`, with one hunk at old line 3 and new line 3 holding those lines

#### Scenario: A new file
- **WHEN** the agent reports a patch with `new file mode 100644`, old side `/dev/null` and two added lines
- **THEN** the entry holds one file change, `add`, with one hunk of the two added lines

#### Scenario: No final newline
- **WHEN** a patch's last added line is followed by `\ No newline at end of file`
- **THEN** that marker is not kept as a line

### Requirement: A patch that can't be read is never an empty file
When a `diffPatch` record can't be read, is of another version, or holds a patch the server refuses (no file, several files, no hunk, a hunk whose line counts disagree with its header, a rename or a binary patch), the item SHALL be kept as a text saying the change to its path couldn't be shown, and SHALL NOT be kept as a file change from its placeholder texts.

#### Scenario: Counts that disagree
- **WHEN** a patch's hunk header says `@@ -1,3 +1,3 @@` and the hunk holds two lines
- **THEN** the entry holds a text item saying the change to the file couldn't be shown, and no file change

#### Scenario: An unknown format
- **WHEN** a `diffPatch` record has `format` `svn`
- **THEN** the entry holds the same text item, and no empty file change

### Requirement: The permission record's title and description
When a permission request carries an AIR `permission` record, the server SHALL use the record's title as the request's title, and SHALL keep its description with the request. The request's options, its tool call and the answer SHALL be read as without the record.

#### Scenario: A plan approval
- **WHEN** the agent asks permission for ExitPlanMode's call `Approve Plan` with a `permission` record titled `Ready to code?`
- **THEN** the permission request's title is `Ready to code?`, and the tool call's title is still `Approve Plan`

#### Scenario: A reason
- **WHEN** the record's description is `Reason: Needed to verify the change.`
- **THEN** the request keeps that description

### Requirement: Failure records are kept as entries
An AIR `sessionFailure` record SHALL be kept as a failure entry in the log at the stream position where it arrived, with its severity (warning or error), category, title, details, reason and the actions it offers that the server knows (retry, login, new session), in the agent's order, without repeats. An unknown category SHALL be kept as unknown. A record the server can't read SHALL add a warning notice saying the agent reported a failure that couldn't be read.

#### Scenario: A spend limit
- **WHEN** the agent sends `session_info_update` with a `sessionFailure` record, id `p1:error`, revision 1, category `limit`, severity `error`, a title and no actions
- **THEN** the log gains a failure entry with that title, category `limit`, severity `error` and no actions

#### Scenario: Unknown actions
- **WHEN** a record's actions are `retry`, `reconnect` and `retry`
- **THEN** the entry's actions are `retry` alone

### Requirement: A failure record's revisions update its entry
A record whose id an entry in the log already holds SHALL replace that entry's record in place when its revision is higher, and SHALL be ignored when its revision is the same or lower. A record with a new id SHALL add a new entry, even when its title and category equal an earlier one's.

#### Scenario: A retry that then fails
- **WHEN** the agent sends a warning record `t1:error` revision 1 `Retrying Claude, attempt 1 of 10.`, then an error record `t1:error` revision 2
- **THEN** the log holds one failure entry, now the error with revision 2's title, at the first record's place

#### Scenario: A stale revision
- **WHEN** after revision 2 the agent sends `t1:error` revision 1 again
- **THEN** the entry is unchanged

### Requirement: A turn ended by an error record fails
When the agent answers a prompt with a `sessionFailure` record of severity error, the server SHALL add or update the failure entry and SHALL end the turn as failed with the record's title, whatever the stop reason, so a waiting prompt is held because the turn failed. A warning record SHALL end the turn by its stop reason. A record on the answer that can't be read SHALL fail the turn.

#### Scenario: A rate limit with a prompt waiting
- **WHEN** a prompt is waiting and the agent answers the running prompt with `stopReason` `end_turn` and an error record `rate_limit`
- **THEN** the log gains the failure entry, the turn is failed with its title, and the waiting prompt is held because the turn failed

#### Scenario: An unreadable record on the answer
- **WHEN** the agent answers with `end_turn` and a `sessionFailure` record missing its `severity`
- **THEN** the turn fails saying the agent reported a failure that couldn't be read, and a waiting prompt is held

### Requirement: A client retries a turn's prompt
A client SHALL be able to ask the server to send a user entry's text and attachments again as a new prompt. The server SHALL add a new user entry with them and send it as a turn. It SHALL refuse with an error saying why when the entry isn't a user entry the log holds, a turn runs, a prompt waits, or the agent isn't ready.

#### Scenario: Retry after a limit
- **WHEN** the turn of user entry 4 failed with an error record and a client retries entry 4
- **THEN** the log gains a user entry with entry 4's text and attachments, and the agent receives it as a new `session/prompt`

#### Scenario: During a turn
- **WHEN** a client retries entry 4 while a turn runs
- **THEN** it gets an error saying a turn is running, and nothing is sent

### Requirement: Compactions are kept as entries
A `compaction_update` or `compaction_summary_chunk` with an id the log doesn't hold SHALL add a compaction entry at the stream position. Later updates of that id SHALL update it in place: its status (in progress, completed, failed, cancelled, or the agent's own), its error, its summary (appended by chunks, replaced by an update's summary), and the facts of its AIR `contextCompaction` record (trigger, tokens before and after, duration). The summary SHALL be bounded as a text entry is.

#### Scenario: An automatic compaction
- **WHEN** the agent sends `compaction_update` `c1` `in_progress`, two summary chunks, then `c1` `completed` with a `contextCompaction` record of trigger `automatic`, 180000 tokens before and 42000 after
- **THEN** the log holds one compaction entry `completed`, trigger `automatic`, 180000 and 42000 tokens, with both chunks' text as its summary

#### Scenario: A failed compaction
- **WHEN** the agent sends `compaction_update` `c2` `failed` with error `context too large`
- **THEN** the entry is failed with that error

### Requirement: The predicted next prompt is kept
The server SHALL keep the session's predicted next prompt, cut at 4 KiB: from a `prompt_suggestions_update`, the first suggestion whose text, joined from its prompt's text blocks, isn't blank; from a `session_info_update`'s `_meta.promptSuggestions`, the first non-blank `text`. An empty list SHALL clear it. Sending a prompt SHALL clear it, and a prediction that arrives while a turn the server sent runs SHALL be ignored. Clients SHALL receive it live and in every replay.

#### Scenario: After a turn
- **WHEN** a turn ends and the agent sends `prompt_suggestions_update` with the suggestions `[{"prompt": [{"type": "text", "text": " "}]}, {"prompt": [{"type": "text", "text": "Run the tests"}]}]`
- **THEN** the session's predicted prompt is `Run the tests`, and a client attaching later receives it

#### Scenario: Spent by the next prompt
- **WHEN** the client then sends a prompt
- **THEN** the predicted prompt is cleared

#### Scenario: The AIR form alone
- **WHEN** a turn ends and an agent that never sent `prompt_suggestions_update` sends `_meta.promptSuggestions` `{"suggestions": [{"text": "Run the tests"}]}`
- **THEN** the session's predicted prompt is `Run the tests`

#### Scenario: An update it can't read
- **WHEN** the agent sends `prompt_suggestions_update` whose `suggestions` is a string
- **THEN** the predicted prompt is unchanged, and the session goes on

### Requirement: One predicted prompt from the two forms
Once a session has received a `prompt_suggestions_update`, the server SHALL ignore the `_meta.promptSuggestions` form of a prediction for the rest of that session, so the same prediction sent in both forms is one prediction, and the standard form's wins where they differ.

#### Scenario: Both forms
- **WHEN** after a turn the agent sends `_meta.promptSuggestions` with `Run the tests` and `prompt_suggestions_update` with `Run the tests`
- **THEN** the session's predicted prompt changes once, to `Run the tests`

#### Scenario: The forms differ
- **WHEN** a session has received a `prompt_suggestions_update`, and after the next turn the agent sends `prompt_suggestions_update` with `Commit it` and then `_meta.promptSuggestions` with `Push it`
- **THEN** the session's predicted prompt is `Commit it`

### Requirement: Predicted prompts can be turned off
When the client starts or continues a session with predicted prompts off, the server SHALL ask the agent not to predict, on `session/new`, `session/load` and `session/resume`. It SHALL keep no prediction the agent sends anyway, in either form. A client that doesn't say SHALL get predictions on.

#### Scenario: Off
- **WHEN** a client starts a Claude session with predicted prompts off
- **THEN** the server's `session/new` carries `_meta.claudeCode.options.promptSuggestions: false`, and a `prompt_suggestions_update` or `_meta.promptSuggestions` the agent still sends leaves the session's predicted prompt empty

#### Scenario: Not said
- **WHEN** a client that predates the setting starts a session
- **THEN** `session/new` carries no such option, and predictions are kept

### Requirement: The end of a load's replay
While a conversation is being continued by `session/load`, a `session_info_update` with AIR's `loadReplayEnd` SHALL end the replay: updates after it, until the load is answered, SHALL be applied as live updates, and a muted replay's count SHALL stop there. The load's answer SHALL still decide whether the continue succeeded. Outside a load the key SHALL be ignored.

#### Scenario: Options after the replay
- **WHEN** a kept log is continued by `session/load`, the agent replays 40 updates, sends `loadReplayEnd`, then `available_commands_update`, then answers the load
- **THEN** the log says 40 updates were replayed, and holds the agent's commands

#### Scenario: A load that fails after the replay
- **WHEN** the agent sends `loadReplayEnd` and then answers the load with an error
- **THEN** the continue fails as a refused load does

### Requirement: Recommended values and efforts are kept with options
The server SHALL keep an option's AIR `recommendedValue` when it names one of the option's choices, and each choice's AIR `reasoningEfforts` (its effort values and the recommended one) when the recommended one is among its values. When a thought-level option still lists a choice `default` and the current model choice's recommended effort is one of the option's choices, the server SHALL record that `default` resolves to it.

#### Scenario: No default rows
- **WHEN** the agent offers the model option `opus`, `sonnet` and `haiku`, current `sonnet`, with `recommendedValue` `sonnet`
- **THEN** the option the client receives lists those three choices, current `sonnet`, recommendation `sonnet`

#### Scenario: A recommendation that isn't a choice
- **WHEN** an option's `recommendedValue` is `gpt-9`, which it doesn't list
- **THEN** the option has no recommendation

#### Scenario: An effort default that resolves
- **WHEN** the effort option lists `default`, `low`, `medium` and `high`, current `default`, and the current model choice's efforts recommend `medium`
- **THEN** the option records that `default` resolves to `medium`

### Requirement: A starting or kept value of default the agent replaced
When an option has a recommendation and no choice `default`, a starting value or a kept value `default` for it SHALL count as already set: the server SHALL send nothing for it and SHALL NOT say it can't be set.

#### Scenario: A profile's default model
- **WHEN** a profile's starting values set `model = "default"`, and the agent's model option, with a recommendation, lists no `default`
- **THEN** no model is set, no notice says the value can't be set, and the first prompt goes as soon as the other values are set

### Requirement: Tool hints, mode kinds and skills are kept
The server SHALL keep a tool call's AIR hint (a command's description, an MCP tool's server and tool, or a skill's name and path), each session mode's kind (standard, plan, auto review or full access) from its AIR `kind`, and which slash commands are skills from their AIR `kind` and `skillPath`. A tool call update without the hint SHALL keep it. An unknown mode kind SHALL be left out.

#### Scenario: An MCP call
- **WHEN** the agent reports tool call `mcp__github__create_issue` with `_meta.jetbrains.air.mcp` `{"server": "github", "tool": "create_issue"}`
- **THEN** its entry holds an MCP hint naming `github` and `create_issue`

#### Scenario: A full access mode
- **WHEN** the agent's mode option lists `bypassPermissions` with AIR `kind` `full_access`
- **THEN** that choice is kept as a full access mode

#### Scenario: A skill command
- **WHEN** the agent offers the command `review` with AIR `kind` `skill` and a `skillPath`
- **THEN** the command is kept as a skill with that path
