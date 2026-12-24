# Spec Delta

## ADDED Requirements

### Requirement: A call names the subagent it messaged
When a `SendMessage` call's input (by `_meta.claudeCode.toolName`) first says whom its message is to, the server SHALL name on the call the one held subagent with that first name (`recipient_kind` `name` or absent) or that session id (`agent`), with the message. With none or several, or another kind, it SHALL name none. A subagent that comes later SHALL NOT change it.

#### Scenario: By name
- **WHEN** subagent `a1` named `lister` is held, and the agent reports a SendMessage call, then its input `to` `lister` with `recipient_kind` `name` and `message` `Now count them`
- **THEN** the call names subagent 1 with the message `Now count them`, before any resume

#### Scenario: By id
- **WHEN** subagents `a2` and `a3` are both named `twin`, and a SendMessage call's input is `to` `a2` with `recipient_kind` `agent`
- **THEN** the call names the subagent announced as `a2`

#### Scenario: A shared name
- **WHEN** two held subagents are named `twin`, and a SendMessage call's input is `to` `twin`
- **THEN** the call names no subagent

#### Scenario: A namesake later
- **WHEN** a SendMessage call to `lister` names subagent 1, and the agent then announces another subagent named `lister`
- **THEN** the call still names subagent 1

#### Scenario: Loaded again
- **WHEN** a load replays into a fresh log a subagent named `lister` under a made-up id, then a SendMessage call with `to` `lister` already in it, and no resume
- **THEN** the call names the replayed subagent

#### Scenario: Loaded again, by id
- **WHEN** that load replays a SendMessage call with `to` `a2` and `recipient_kind` `agent`, an id that announced nothing in the replay
- **THEN** the call names no subagent

#### Scenario: Another agent
- **WHEN** an agent that sends no `_meta.claudeCode` reports a call whose input is `to` `lister` with a `message`
- **THEN** the call names no subagent

### Requirement: Chunks with two message ids are two messages
A message, thought or user chunk whose `messageId` differs from the open message's SHALL start a new entry, live and in a replay, in the main log and a subagent's. A chunk without an id SHALL go on with the open message, and an id that follows none SHALL become the open message's.

#### Scenario: Two in a row
- **WHEN** the agent sends an `agent_message_chunk` `I'll give you the product of 8 and 13.` with message id `m1`, then `104` with `m2`, and nothing between them
- **THEN** the log holds two agent messages, `I'll give you the product of 8 and 13.` and `104`

#### Scenario: One message in pieces
- **WHEN** the agent sends the chunks `Hel`, `lo` and `!` with message id `m1`, the second with no id
- **THEN** the log holds one agent message, `Hello!`

#### Scenario: Across a core restart
- **WHEN** the agent sent the chunk `One` with message id `m1`, the terminal server restarts, and it sends ` more` with `m1` and then `Two` with `m2`
- **THEN** the log holds the messages `One more` and `Two`

### Requirement: Subagent entries and messages are protocol 4 forms
A subagent entry SHALL be an entry kind of client protocol 4 carrying the subagent's number and nothing else, so its encoding never grows with the subagent's name, task or state. A subagent message entry SHALL be another kind carrying the subagent's number and its task, left out when there is none. The subagent a call messaged SHALL be a hint of the call, carrying the subagent's number and the message.

#### Scenario: It decodes
- **WHEN** a protocol 4 client decodes the event adding a subagent entry naming subagent 3
- **THEN** it decodes as an added subagent entry naming subagent 3, and encodes back to the same bytes

#### Scenario: A message entry decodes
- **WHEN** a protocol 4 client decodes the event adding a subagent message entry for subagent 3 with the task `Now count them`
- **THEN** it decodes as that entry, and encodes back to the same bytes

#### Scenario: A call that messaged a subagent
- **WHEN** a protocol 4 client decodes a tool call's change whose hint names subagent 3 with the message `Now count them`
- **THEN** it decodes as that hint, and encodes back to the same bytes

## MODIFIED Requirements

### Requirement: The transcript log
The server SHALL keep each agent session's conversation as a log of entries, whether or not a client is attached: user messages, agent messages, thoughts, tool calls, permission requests with their outcome, questions (form elicitations) with their outcome, and notices, each with an id that stays the same for the session's life, plus the turn state, the agent's own turn and the agent's state. A message's chunks SHALL merge into one entry, and a tool call's updates SHALL change its entry.

#### Scenario: Chunks merge
- **WHEN** the agent sends three `agent_message_chunk` updates `Hel`, `lo` and `!` in one turn
- **THEN** the log holds one agent message entry with text `Hello!`

#### Scenario: Tool call updated by id
- **WHEN** the agent sends `tool_call` with id `call_1` and status `pending`, then `tool_call_update` for `call_1` with status `completed`
- **THEN** the log holds one tool call entry for `call_1`, with its title and status `completed`

#### Scenario: Unknown update kind
- **WHEN** the agent sends a `session/update` with an update kind the server does not know, then an agent message chunk
- **THEN** the unknown update changes nothing, and the chunk is added as usual

#### Scenario: A question in the log
- **WHEN** the agent sends a form elicitation asking `Which database?` and the client answers it
- **THEN** the log holds one question entry with the form and the values the client sent

### Requirement: A subagent's resume is marked in its parent's log
When the agent resumes a held subagent, the server SHALL add a subagent message entry to its parent's log, last, with its number and the resume's task (bounded, none when empty), unless a call that sent it that message still has no resume. A call that failed, was refused or cancelled, or was unfinished when its turn ended SHALL count as having sent none. The record SHALL keep its name, take the new task or none, and run again. A muted replay's resume SHALL add none.

#### Scenario: Resumed with a task
- **WHEN** subagent `a1` named `lister` has ended, and the agent sends `subagent_spawned` for `a1:generation:2` named `List files in directory` with the task `Now count them`, and no call sent it
- **THEN** subagent 1 runs again named `lister` with the task `Now count them`, and the main log gains a message entry for subagent 1 with that task, and no subagent entry

#### Scenario: Resumed without a task
- **WHEN** the agent sends `subagent_spawned` for `a1:generation:2` with an empty task
- **THEN** the main log gains a message entry for subagent 1 with no task

#### Scenario: Resumed twice
- **WHEN** the agent resumes `a1` as `a1:generation:2`, writes `again`, then resumes it as `a1:generation:3`, neither sent by a call
- **THEN** the main log holds a message entry, the agent message `again`, then a second message entry

#### Scenario: Sent by a call
- **WHEN** a SendMessage call names subagent 1 with the message `Now count them`, and the agent resumes `a1` with the task `Now count them`, twice
- **THEN** the first resume adds no entry, and the second adds a message entry

#### Scenario: Its call failed
- **WHEN** a SendMessage call naming subagent 1 with the message `Again` fails, and the agent then resumes `a1` with the task `Again`
- **THEN** the main log gains a message entry for subagent 1

#### Scenario: Its call was refused
- **WHEN** the user rejects the permission request of a SendMessage call naming subagent 1 with the message `Again`, and the agent then resumes `a1` with the task `Again`
- **THEN** the main log gains a message entry for subagent 1

#### Scenario: A restart between a call and its resume
- **WHEN** a SendMessage call names subagent 1 with the message `Again`, the terminal server restarts before the call completes, and the agent then resumes `a1` with the task `Again`
- **THEN** the main log gains no message entry

## REMOVED Requirements

### Requirement: A resume names the SendMessage call that sent it
**Reason**: The call names the subagent itself, with no resume needed.
**Migration**: None: protocol 4 and the checkpoint are unreleased.

### Requirement: Subagent entries are protocol 4 forms
**Reason**: A message entry no longer has a name or a call; "Subagent entries and messages are protocol 4 forms" replaces it.
**Migration**: None: protocol 4 is unreleased.
