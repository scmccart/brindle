# Spec Delta

## ADDED Requirements

### Requirement: A subagent's start is marked in its parent's log
When the server keeps a new subagent's record from `subagent_spawned`, it SHALL add a subagent entry naming the subagent's number to its parent's log, after what the parent's log already holds, whether or not the subagent is linked to a call. An announcement of a subagent already held, one the server doesn't keep, a muted replay's, and one whose parent's log is gone SHALL add no subagent entry.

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

### Requirement: A subagent's resume is marked in its parent's log
When the agent announces a subagent the server already holds (a resume), the server SHALL add a subagent message entry to its parent's log, after what that log already holds, naming the subagent's number and carrying the task the announcement sent, cleaned and bounded as a subagent's task is, or no task when it sent none. The subagent's record SHALL take the new name and task and run again. A muted replay's announcement SHALL add none.

#### Scenario: Resumed with a task
- **WHEN** subagent `child-1` has ended, and the agent sends `subagent_spawned` for `child-1` again with the task `Now count them`
- **THEN** subagent 1 runs again with the task `Now count them`, the main log gains a message entry naming subagent 1 with the task `Now count them`, and no second subagent entry

#### Scenario: Resumed without a task
- **WHEN** the agent sends `subagent_spawned` for the held `child-1` with no task
- **THEN** the main log gains a message entry naming subagent 1 with no task

#### Scenario: Resumed twice
- **WHEN** the agent resumes `child-1` twice, writing `again` between the two
- **THEN** the main log holds a message entry, the agent message `again`, then a second message entry, each naming subagent 1

### Requirement: Subagent entries are protocol 4 forms
A subagent entry SHALL be an entry kind of client protocol 4 carrying the subagent's number and nothing else, so its encoding never grows with the subagent's name, task or state. A subagent message entry SHALL be another kind carrying the subagent's number and its message's task, left out when there is none.

#### Scenario: It decodes
- **WHEN** a protocol 4 client decodes the event adding a subagent entry naming subagent 3
- **THEN** it decodes as an added subagent entry naming subagent 3, and encodes back to the same bytes

#### Scenario: A message entry decodes
- **WHEN** a protocol 4 client decodes the event adding a subagent message entry naming subagent 3 with the task `Now count them`
- **THEN** it decodes as that entry, and encodes back to the same bytes

## MODIFIED Requirements

### Requirement: A subagent is linked to the call that started it
The server SHALL link a subagent to the tool call that started it, in its parent's log, only from what the agent sent: the first of the subagent's updates naming as its parent tool use a call its parent's log holds. When none does, the subagent SHALL stay unlinked, reachable from its subagent entry's line, the background-work menu and Next Subagent.

#### Scenario: Linked by its parent tool use
- **WHEN** the main log holds tool calls `call_a` and `call_b`, and subagent `child-1`'s first tool call carries `_meta.claudeCode.parentToolUseId` `call_b`
- **THEN** `child-1` is linked to `call_b`

#### Scenario: A call the log doesn't hold
- **WHEN** subagent `child-1`'s tool calls carry `_meta.claudeCode.parentToolUseId` `toolu_9`, a call the agent never reported
- **THEN** the subagent is unlinked
