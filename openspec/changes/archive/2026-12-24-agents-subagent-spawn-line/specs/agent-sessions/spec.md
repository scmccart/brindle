# Spec Delta

## ADDED Requirements

### Requirement: A subagent's start is marked in its parent's log
When the server keeps a new subagent's record from `subagent_spawned`, it SHALL add a subagent entry naming the subagent's number to its parent's log, after what the parent's log already holds, whether or not the subagent is linked to a call. A resume, an announcement the server doesn't keep, and a muted replay's SHALL add no subagent entry.

#### Scenario: Claude's subagent
- **WHEN** the agent sends an `agent_message_chunk` `I'll look.` on the conversation, then `subagent_spawned` for `child-1` named `Explore`, then a `tool_call` `echo done` on the conversation
- **THEN** the main log holds the agent message, a subagent entry naming subagent 1, and the tool call, in that order

#### Scenario: Two at once
- **WHEN** the agent sends `subagent_spawned` for `child-1` and then for `child-2` on the conversation
- **THEN** the main log holds a subagent entry naming subagent 1 followed by one naming subagent 2

#### Scenario: A nested subagent
- **WHEN** subagent `child-1` is announced, then `subagent_spawned` for `child-2` arrives on session `child-1`
- **THEN** `child-1`'s log holds a subagent entry naming `child-2`'s number, and the main log holds none for it

#### Scenario: Linked later
- **WHEN** the main log holds the Skill call `call_2`, the agent announces subagent `child-1`, and `child-1`'s first tool call names `call_2` as its parent tool use
- **THEN** the main log holds a subagent entry naming subagent 1, and subagent 1 is linked to `call_2`

#### Scenario: Past the bound
- **WHEN** the session holds 64 subagents and the agent announces another
- **THEN** no log gains a subagent entry for it

#### Scenario: A muted replay
- **WHEN** a load replays a conversation into a kept log whose subagent entry names subagent 1, and the replay announces the subagent again under another id
- **THEN** the log holds the one subagent entry it held, no message entry is added, and no subagent is added

#### Scenario: A shown replay
- **WHEN** a load replays Claude's conversation into a fresh log, sending the replayed user message, then `subagent_spawned` for a made-up replay id, the subagent's history, the conversation's later calls, and the subagent's end right before the replay's end
- **THEN** the log holds the user message, then a subagent entry naming the replayed subagent, then the later calls, and the subagent runs until the replay's end

#### Scenario: Kept across a restart
- **WHEN** the main log holds a subagent entry naming subagent 1 and the terminal server restarts
- **THEN** the main log still holds the entry, and subagent 1's record is still there

### Requirement: A subagent is resumed under a generation id
A `subagent_spawned` whose id is a held subagent's id, or that id followed by `:generation:N` with `N` a positive integer, SHALL resume that subagent and keep no new one. Every later update, permission request and state update carrying a resumed generation's id SHALL go to the held subagent. A generation id whose subagent isn't held SHALL announce nothing, and its traffic SHALL be dropped as an unannounced session's, or counted with a muted replay whose subagent it is.

#### Scenario: Claude's SendMessage
- **WHEN** subagent `a1` named `lister` has completed, the agent sends `subagent_spawned` for `a1:generation:2` named `List files in directory`, a `config_option_update` on `a1:generation:2`, an `agent_message_chunk` `1 file` on `a1`, and `subagent_state_update` `completed` for `a1:generation:2`
- **THEN** the session holds one subagent, `lister`, whose log ends with the agent message `1 file`, and it is ended, completed

#### Scenario: A generation of no held subagent
- **WHEN** no subagent `zz` was announced, and the agent sends `subagent_spawned` for `zz:generation:2`, then an `agent_message_chunk` on `zz:generation:2`
- **THEN** no subagent is added and no log changes

#### Scenario: Not a generation id
- **WHEN** subagent `a1` is held and the agent sends `subagent_spawned` for `a1:generation:0`
- **THEN** the session holds a second subagent, announced under that id

### Requirement: A subagent's resume is marked in its parent's log
When the agent resumes a held subagent, the server SHALL add a subagent message entry to its parent's log, after what that log already holds, naming the subagent's number and carrying the name and the task the resume sent, each cleaned and bounded as a subagent's are, the task left out when empty. The subagent's record SHALL keep its name, take the new task (none, when the resume sent none) and run again. A muted replay's resume SHALL add none.

#### Scenario: Resumed with a task
- **WHEN** subagent `a1` named `lister` has ended, and the agent sends `subagent_spawned` for `a1:generation:2` named `List files in directory` with the task `Now count them`
- **THEN** subagent 1 runs again named `lister` with the task `Now count them`, the main log gains a message entry naming subagent 1 with the name `List files in directory`, the task `Now count them` and no call, and no subagent entry

#### Scenario: Resumed without a task
- **WHEN** the agent sends `subagent_spawned` for `a1:generation:2` with an empty task
- **THEN** the main log gains a message entry naming subagent 1 with no task

#### Scenario: Resumed twice
- **WHEN** the agent resumes `a1` as `a1:generation:2`, writes `again`, then resumes it as `a1:generation:3`
- **THEN** the main log holds a message entry, the agent message `again`, then a second message entry, each naming subagent 1

### Requirement: A resumed subagent's answer is a message of its own
What a subagent says after a resume SHALL be a new entry of its log, never more of the message it ended on before.

#### Scenario: Its answer after a resume
- **WHEN** subagent `a1` said `Three files.` and completed, the agent resumes it, and it says `One folder.`
- **THEN** `a1`'s log holds the message `Three files.`, then the message `One folder.`

### Requirement: A resume names the SendMessage call that sent it
At a resume under a generation id on the conversation, the message entry SHALL name the oldest unnamed, unfailed `SendMessage` call (by `_meta.claudeCode.toolName`) of the conversation's turn whose input's `to`, else `recipient`, equals the subagent's first name and whose `message` equals the resume's task, both as the server keeps them. It SHALL name none while such a call's input hasn't come, when two held subagents share that name, nor when the resume has no task.

#### Scenario: Claude's SendMessage
- **WHEN** subagent `a1` named `lister` completed, the agent reports call `toolu_01` with tool name `SendMessage`, its input `to` `lister` and `message` `Now count them`, then resumes `a1` as `a1:generation:2` with the task `Now count them`
- **THEN** the message entry names subagent 1 and the call `toolu_01`

#### Scenario: Two different messages
- **WHEN** the agent sends SendMessage calls to `lister` with `Count them` and then `Sort them`, then resumes `a1` with the task `Sort them`, then with `Count them`
- **THEN** the first message entry names the second call and the second names the first

#### Scenario: Two identical messages
- **WHEN** the agent sends two SendMessage calls to `lister` with `Again`, then resumes `a1` twice with the task `Again`
- **THEN** the first message entry names the first call and the second names the second

#### Scenario: A failed SendMessage
- **WHEN** a SendMessage call to `lister` with `Again` fails, the agent sends another with `Again`, and then resumes `a1` with the task `Again`
- **THEN** the message entry names the second call, and the failed one stays a plain call

#### Scenario: The input comes after the resume
- **WHEN** the agent reports a SendMessage call, resumes `a1` before the call's input, then sends the input naming `lister`
- **THEN** the message entry names no call, and no later resume names that call

#### Scenario: A shared name
- **WHEN** two held subagents are named `lister`, and a SendMessage call to `lister` comes before a resume of one of them with its message as the task
- **THEN** the message entry names no call

#### Scenario: Another agent
- **WHEN** an agent that sends no `_meta.claudeCode` resumes a held subagent
- **THEN** the message entry names no call

### Requirement: Subagent entries are protocol 4 forms
A subagent entry SHALL be an entry kind of client protocol 4 carrying the subagent's number and nothing else, so its encoding never grows with the subagent's name, task or state. A subagent message entry SHALL be another kind carrying the subagent's number, the name its resume sent, its task, and the call that sent it, the task and the call each left out when there is none.

#### Scenario: It decodes
- **WHEN** a protocol 4 client decodes the event adding a subagent entry naming subagent 3
- **THEN** it decodes as an added subagent entry naming subagent 3, and encodes back to the same bytes

#### Scenario: A message entry decodes
- **WHEN** a protocol 4 client decodes the event adding a subagent message entry naming subagent 3 with the name `List files in directory` and the task `Now count them`
- **THEN** it decodes as that entry, and encodes back to the same bytes

#### Scenario: A message entry naming its call
- **WHEN** a protocol 4 client decodes the event adding a subagent message entry naming subagent 3 and call entry 7
- **THEN** it decodes as that entry with call 7, and encodes back to the same bytes

## MODIFIED Requirements

### Requirement: A subagent's state
A subagent SHALL be running from its announcement (again when resumed), blocked while its log holds an unanswered permission request, and ended once the agent sends its `subagent_state_update`, or one for the generation that resumed it: completed, failed, cancelled, disconnected, or ended under the name of a state the server doesn't know. Its log's turn SHALL follow its state. When the agent stops, every subagent still running or blocked SHALL end disconnected.

#### Scenario: Completed
- **WHEN** subagent `child-1` runs and the agent sends `subagent_state_update` for it with `completed`
- **THEN** the subagent is ended, completed, and its log's turn has ended

#### Scenario: Blocked on a request
- **WHEN** the agent asks permission on session `child-1`
- **THEN** the request is in `child-1`'s log, the subagent is blocked, the main turn's state is unchanged, and once the request is answered the subagent is running again

#### Scenario: The agent exits
- **WHEN** the agent process exits while subagent `child-1` runs
- **THEN** `child-1` is ended, disconnected

#### Scenario: A resumed generation ends
- **WHEN** subagent `child-1` completed, was resumed as `child-1:generation:2`, and the agent sends `subagent_state_update` for `child-1:generation:2` with `completed`
- **THEN** `child-1` is ended, completed, and its log's turn has ended

### Requirement: A subagent is linked to the call that started it
The server SHALL link a subagent to the tool call that started it, in its parent's log, only from what the agent sent: the first of the subagent's updates naming as its parent tool use a call its parent's log holds. When none does, the subagent SHALL stay unlinked, reachable from its subagent entry's line, the conversation menu and Next Subagent.

#### Scenario: Linked by its parent tool use
- **WHEN** the main log holds tool calls `call_a` and `call_b`, and subagent `child-1`'s first tool call carries `_meta.claudeCode.parentToolUseId` `call_b`
- **THEN** `child-1` is linked to `call_b`

#### Scenario: A call the log doesn't hold
- **WHEN** subagent `child-1`'s tool calls carry `_meta.claudeCode.parentToolUseId` `toolu_9`, a call the agent never reported
- **THEN** the subagent is unlinked
