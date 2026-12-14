## MODIFIED Requirements

### Requirement: The server declares AIR and compaction
In every agent session's `initialize`, whatever its profile, agent or settings, the server SHALL declare AIR in `clientCapabilities._meta.jetbrains.air` at `version` 1 with exactly the capabilities `diffPatch`, `sessionFailure`, `recommendedValue`, `loadReplayEnd`, `planContentDelta`, `sessionIndex`, `sessionRewind`, `asyncTasks`, `nativeSubagentSessions` and `backgroundSubagents`, and `clientCapabilities.session` `compaction`, `promptSuggestions` and `cursors`, but not `clientCapabilities.subagents`. The rest of `initialize` SHALL be as without them.

#### Scenario: Initialize
- **WHEN** a client starts an agent session running the fake ACP agent
- **THEN** the agent receives `initialize` with `session.compaction`, `session.promptSuggestions`, `session.cursors` and `_meta.jetbrains.air` holding `version` 1 and the capabilities `diffPatch`, `sessionFailure`, `recommendedValue`, `loadReplayEnd`, `planContentDelta`, `sessionIndex`, `sessionRewind`, `asyncTasks`, `nativeSubagentSessions` and `backgroundSubagents`, beside the capabilities it had before, and no `clientCapabilities.subagents`

#### Scenario: Every profile declares AIR
- **WHEN** two agent sessions start with different profiles and agents
- **THEN** each agent receives the same AIR declaration in its `initialize`

### Requirement: Keys the server reads aren't kept twice
Of a `session_info_update`, the keys the server reads into the log (a predicted prompt, a failure record, the end of a load's replay and the goal) SHALL NOT also be kept with the conversation's other keys. Within the AIR namespace, each key SHALL replace only its own kept value, so an update naming one AIR key keeps the others, and a namespace left with nothing but its version SHALL NOT be kept.

#### Scenario: A read key isn't kept twice
- **WHEN** the agent sends `session_info_update` with only `_meta.promptSuggestions` `{"suggestions": [{"text": "Run the tests"}]}`, and no `prompt_suggestions_update` came before it
- **THEN** the log holds the predicted prompt `Run the tests`, and the conversation's kept keys are unchanged

#### Scenario: The goal isn't kept twice
- **WHEN** the agent sends `session_info_update` with `_meta.jetbrains.air` `{"version": 1, "goal": {"objective": "Ship", "status": "active"}}`
- **THEN** the session's goal is `Ship`, active, and the conversation's kept keys hold no `goal`

#### Scenario: AIR keys merge one by one
- **WHEN** the agent sends `session_info_update` with `_meta.jetbrains.air` `{"version": 1, "badge": "beta"}`, then one with `_meta.jetbrains.air` `{"version": 1, "loadReplayEnd": true}`
- **THEN** the conversation still keeps `badge`, and keeps no `loadReplayEnd`

### Requirement: A cleared conversation is cut from the log
When the new session is ready, the server SHALL cut every entry, plan, queued and held prompt, the usage, every subagent conversation and its record, every background task and the goal of the old conversation from the log with one cleared event, followed by the new conversation, so a later attach or page shows only the new conversation. Kept attachment text only the cut entries named SHALL be removed as trimmed entries' is. A subagent conversation's number SHALL NOT be given again after a clear.

#### Scenario: Reattached
- **WHEN** a conversation was cleared and a client attaches
- **THEN** the replay holds only the new conversation's entries

#### Scenario: Nothing cut before the new session
- **WHEN** a clear's `session/new` is sent and not yet answered
- **THEN** the log still holds the old conversation

#### Scenario: Subagents and tasks go with it
- **WHEN** the old conversation had a subagent and a running background task, and its clear's new session is ready
- **THEN** the session holds no subagent, no task and no goal, and the next subagent the agent starts gets a number the cleared one didn't have

## ADDED Requirements

### Requirement: A subagent is a conversation of its own
When the agent announces a subagent with `subagent_spawned` on the session's conversation or on one of its subagents, the server SHALL keep a record of it (its number, parent, name, task and state) and a log of its own, whose first entry SHALL be the subagent's prompt as relayed text when the announcement carries one. Every later update and permission request carrying the subagent's session id SHALL go into its log, not the main one. An update from a session no one announced SHALL be dropped.

#### Scenario: A subagent's text
- **WHEN** the agent sends `subagent_spawned` for `child-1` named `Explore` with prompt `List the files`, then an `agent_message_chunk` `Found 3 files` on session `child-1`
- **THEN** the session holds a subagent `Explore`, running, whose log holds the relayed text `List the files` and then the agent message `Found 3 files`, and the main log holds neither

#### Scenario: No prompt
- **WHEN** the agent sends `subagent_spawned` for `child-1` named `List files` with task `Delegated task for List files` and no prompt
- **THEN** the session holds a subagent `List files` with that task, and its log holds no entry

#### Scenario: A nested subagent
- **WHEN** subagent `child-1` is announced, then `subagent_spawned` for `child-2` arrives on session `child-1`
- **THEN** `child-2`'s parent is `child-1`'s conversation

#### Scenario: An unannounced session
- **WHEN** the agent sends an `agent_message_chunk` on session `other` that no `subagent_spawned` announced
- **THEN** neither the main log nor any subagent's log changes

### Requirement: A subagent's session state is the root's to say
A subagent session's options, commands, usage, session details and predicted prompts SHALL be ignored.

#### Scenario: A subagent's options
- **WHEN** the agent sends `config_option_update` on subagent session `child-1`
- **THEN** the session's options are unchanged

### Requirement: A subagent's state
A subagent SHALL be running from its announcement (again when announced again), blocked while its log holds an unanswered permission request, and ended once the agent sends its `subagent_state_update`: completed, failed, cancelled, disconnected, or ended under the name of a state the server doesn't know. Its log's turn SHALL follow its state. When the agent stops, every subagent still running or blocked SHALL end disconnected.

#### Scenario: Completed
- **WHEN** subagent `child-1` runs and the agent sends `subagent_state_update` for it with `completed`
- **THEN** the subagent is ended, completed, and its log's turn has ended

#### Scenario: Blocked on a request
- **WHEN** the agent asks permission on session `child-1`
- **THEN** the request is in `child-1`'s log, the subagent is blocked, the main turn's state is unchanged, and once the request is answered the subagent is running again

#### Scenario: The agent exits
- **WHEN** the agent process exits while subagent `child-1` runs
- **THEN** `child-1` is ended, disconnected

### Requirement: A subagent's permission requests are answered in its conversation
A client SHALL answer a subagent's permission request by naming the subagent's conversation with the entry, and the server SHALL send the answer to the agent for that request. A cancel of the session SHALL answer every pending request in every subagent's log cancelled.

#### Scenario: Answered
- **WHEN** subagent `child-1`'s log holds a permission request and a client answers it with option `allow`
- **THEN** the agent receives the answer `allow` for that request

### Requirement: A subagent is linked to the call that started it
The server SHALL link a subagent to the tool call that started it, in its parent's log, only from what the agent sent: the first of the subagent's updates naming as its parent tool use a call its parent's log holds. When none does, the subagent SHALL stay unlinked, reachable from the background-work menu alone.

#### Scenario: Linked by its parent tool use
- **WHEN** the main log holds tool calls `call_a` and `call_b`, and subagent `child-1`'s first tool call carries `_meta.claudeCode.parentToolUseId` `call_b`
- **THEN** `child-1` is linked to `call_b`

#### Scenario: A call the log doesn't hold
- **WHEN** subagent `child-1`'s tool calls carry `_meta.claudeCode.parentToolUseId` `toolu_9`, a call the agent never reported
- **THEN** the subagent is unlinked

### Requirement: Subagent conversations are bounded
A session SHALL hold at most 64 subagents; a later one's traffic SHALL be dropped and the main log SHALL say so once. At most 4 subagent logs SHALL be kept: another subagent's log SHALL replace the log of the subagent that ended first, whose record SHALL then say its log is gone, and when every kept log's subagent still runs the new subagent SHALL keep its record with no log. The kept logs SHALL survive a restart of the terminal server.

#### Scenario: A fifth log
- **WHEN** four subagents have logs, the first of them has ended, and a fifth is announced
- **THEN** the fifth has a log, and the first's record says its log is gone

#### Scenario: Every kept subagent still runs
- **WHEN** four subagents have logs and still run, and a fifth is announced
- **THEN** the fifth has a record that says it has no log, and the four keep theirs

#### Scenario: Kept across a restart
- **WHEN** subagent `child-1` has a kept log and the terminal server restarts
- **THEN** `child-1`'s record and its log's entries are still there

### Requirement: A subagent's log is trimmed
A subagent's log SHALL be trimmed as the main log is, within 624 KiB, its text entries holding at most 128 KiB each, streamed text past that continuing in a new entry. A log whose newest entry alone is too large for its trim SHALL be dropped, its record then saying its log is gone.

#### Scenario: A long subagent conversation
- **WHEN** subagent `child-1`'s log passes 624 KiB
- **THEN** its oldest entries are dropped until it is within its trim mark, and its newest entry is kept

#### Scenario: Long streamed text
- **WHEN** subagent `child-1` streams 200 KiB of text in one message
- **THEN** its log holds the text in two entries

### Requirement: A client watches one subagent conversation
On protocol 4, when the server's welcome says it can, a client SHALL be able to watch one subagent conversation of an attached session at a time: the server SHALL answer with its newest page, then send its events, until a later watch replaces it, a watch of none ends it, or the client detaches. A subagent's events SHALL go only to a client watching it; its record, with the main log, to the attached client. A watch of a subagent not held, or whose log is gone, SHALL be refused.

#### Scenario: Watching
- **WHEN** subagent `child-1` has five entries and a client watches it, and then the agent sends a sixth
- **THEN** the client receives a page holding the five entries, then the sixth

#### Scenario: Not watching
- **WHEN** a client watching `child-1` detaches, another client attaches to the session and doesn't watch, and the agent sends an entry on `child-1`, then ends it
- **THEN** the second client receives neither the entry nor anything else of `child-1`'s conversation, and receives the change to `child-1`'s record; once it watches `child-1`, its page holds the entry

#### Scenario: A gone log
- **WHEN** a client watches a subagent whose log is gone
- **THEN** the server answers with an error that says the subagent's conversation is no longer kept

### Requirement: Older entries of a subagent conversation
A client SHALL be able to fetch a subagent conversation's older entries as it fetches the main log's.

#### Scenario: Fetched
- **WHEN** a client watching `child-1` holds its newest page and fetches the entries before it
- **THEN** it receives `child-1`'s older entries, and none of the main log's

### Requirement: A turn ends while subagents work
A prompt's turn SHALL end when the agent answers the prompt, also while a subagent it started still runs. The subagent's updates and requests, and the agent's own updates after the answer, SHALL be applied as they arrive.

#### Scenario: A background subagent
- **WHEN** the agent starts a subagent, answers the prompt `end_turn`, and then sends the subagent's text
- **THEN** the turn has ended, a waiting prompt is sent, and the subagent's text is in its log

### Requirement: Background tasks are kept with the session
The server SHALL keep each background task the agent announces with `async_task_spawned`, on the conversation or a subagent: its id, conversation, name, kind (an unknown one by its name), description, summary, output file, tool call once known, whether it can be stopped, and state, changed only by the fields `async_task_progress` and `async_task_state_update` carry; an unknown state SHALL change nothing. When the agent stops, every running or paused task SHALL be lost.

#### Scenario: A background command
- **WHEN** the agent sends `async_task_spawned` for task `t1` of kind `shell` with tool call `call_1`, then `async_task_state_update` `completed`
- **THEN** the session holds task `t1`, from `call_1`, completed

#### Scenario: A late tool call
- **WHEN** task `t1` was announced without a tool call, and an `async_task_progress` for it names `call_1`
- **THEN** task `t1` is from `call_1`, and its other fields are unchanged

#### Scenario: The agent exits
- **WHEN** the agent exits while task `t1` runs
- **THEN** task `t1` is lost

### Requirement: Background tasks are bounded
At most 32 tasks SHALL be kept: another SHALL remove the task that ended first, and when none has ended the new task SHALL be dropped with a notice.

#### Scenario: A thirty-third task
- **WHEN** the session holds 32 tasks, the oldest of them completed, and the agent announces another
- **THEN** the completed task is removed and the new one kept

### Requirement: A backgrounded tool call
A tool call whose update carries `_meta.jetbrains.air.asyncTasks.backgrounded: true` SHALL be marked backgrounded, and the mark SHALL stay through later updates without it.

#### Scenario: Backgrounded
- **WHEN** tool call `call_1` ends `completed` with the backgrounded mark
- **THEN** its entry is completed and backgrounded

### Requirement: Stopping a background task
On protocol 4, a client SHALL be able to ask the server to stop a background task, when the server's welcome says it can. The server SHALL send `_session/async_task/stop` to the agent for the task's own session and answer once the agent does: success when the agent says it stopped, else an error saying the agent didn't stop it. The server SHALL refuse without asking the agent when the task is unknown, has ended, can't be stopped, or the agent isn't ready, saying which.

#### Scenario: Stopped
- **WHEN** task `t1` runs and a client asks to stop it, and the agent answers `{"stopped": true}` and sends `async_task_state_update` `stopped`
- **THEN** the client's request succeeds and task `t1` is stopped

#### Scenario: Not stopped
- **WHEN** task `t1` runs, a client asks to stop it, and the agent answers `{"stopped": false}`
- **THEN** the client's request fails saying the agent didn't stop `t1`

#### Scenario: Already ended
- **WHEN** a client asks to stop task `t1`, which has completed
- **THEN** the agent receives nothing, and the client's request fails saying `t1` had already ended

### Requirement: The agent's goal
The server SHALL keep the goal the agent reports in `session_info_update._meta.jetbrains.air.goal`: its objective, its status (active, paused, blocked, limited or complete), the tokens it has used, its token budget and the seconds it has run when given, and which of pause, resume and clear the agent's `initialize` advertised for `_session/goal`. A `null` goal SHALL clear it. A goal with an unknown status or no objective SHALL change nothing. A cancelled turn SHALL NOT clear the goal.

#### Scenario: Set and cleared
- **WHEN** the agent reports goal `Ship` active with 6149 tokens used in 17 seconds, then `goal: null`
- **THEN** the session holds goal `Ship`, active, 6149 tokens, 17 seconds, and then no goal

#### Scenario: An unknown status
- **WHEN** the session holds goal `Ship` active and the agent reports it with status `dreaming`
- **THEN** the session still holds goal `Ship`, active

### Requirement: An older goal snapshot changes nothing
A goal whose `updatedAt` is earlier than the kept goal's SHALL change nothing. A goal without `updatedAt` SHALL always apply.

#### Scenario: An older snapshot
- **WHEN** the session holds goal `Ship` complete with `updatedAt` 1797033889000, and the agent reports it active with `updatedAt` 1797033871000
- **THEN** the session still holds goal `Ship`, complete

### Requirement: Pausing, resuming and clearing the goal
On protocol 4, when the server's welcome says it can, a client SHALL be able to ask the server to pause, resume or clear the goal. The server SHALL send `_session/goal` with that action and answer as the agent does. It SHALL refuse without asking the agent when the session holds no goal or the agent didn't advertise the action.

#### Scenario: Cleared
- **WHEN** the session holds a goal, the agent advertised `clear`, and a client asks to clear it
- **THEN** the agent receives `_session/goal` with action `clear`

#### Scenario: Not advertised
- **WHEN** the agent advertised only `set` and `clear`, and a client asks to pause the goal
- **THEN** the agent receives nothing, and the request fails saying the agent can't pause its goal

### Requirement: An approved plan names its file
When ExitPlanMode's tool call carries `rawInput.planFilePath`, an absolute path, and the agent then sends a Markdown plan whose id is `plan-mode:` followed by that call's id and which names no file, the plan SHALL name that path as its file. The server SHALL NOT read the file.

#### Scenario: A plan's file
- **WHEN** tool call `toolu_1` carries `rawInput.planFilePath` `/home/u/.claude/plans/tidy.md`, and the agent sends a Markdown plan `plan-mode:toolu_1`
- **THEN** the plan's file is `/home/u/.claude/plans/tidy.md`
