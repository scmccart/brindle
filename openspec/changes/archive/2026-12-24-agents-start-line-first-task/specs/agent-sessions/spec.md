# Spec Delta

## MODIFIED Requirements

### Requirement: A subagent's resume is marked in its parent's log
When the agent resumes a held subagent, the server SHALL add a subagent message entry to its parent's log, last, with its number and the resume's task (bounded, none when empty), unless a call that sent it that message still has no resume. A call that failed, was refused or cancelled, or was unfinished when its turn ended SHALL count as having sent none. The record SHALL keep its name and the task it was started with, or none, and run again. A muted replay's resume SHALL add none.

#### Scenario: Resumed with a task
- **WHEN** subagent `a1` named `lister` with the task `List the files` has ended, and the agent sends `subagent_spawned` for `a1:generation:2` named `List files in directory` with the task `Now count them`, and no call sent it
- **THEN** subagent 1 runs again named `lister` with the task `List the files`, and the main log gains a message entry for subagent 1 with the task `Now count them`, and no subagent entry

#### Scenario: Resumed without a task
- **WHEN** the agent sends `subagent_spawned` for `a1:generation:2` with an empty task
- **THEN** the main log gains a message entry for subagent 1 with no task

#### Scenario: Started without a task
- **WHEN** the agent announced subagent `a1` with an empty task, and resumes it as `a1:generation:2` with the task `Now count them`
- **THEN** subagent 1's record still has no task, and the main log gains a message entry with the task `Now count them`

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
