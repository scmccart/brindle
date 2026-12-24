# Spec Delta

## MODIFIED Requirements

### Requirement: A line where a subagent was messaged
A subagent message entry SHALL be drawn, at its place, as a line with the `bot` icon reading `Messaged NAME`, `NAME` the subagent's name as the conversation menu shows it, with the task it holds beneath it under the start line's rule, and no task line when it holds none. The line SHALL show no state of the subagent, SHALL be drawn whether or not a call is linked to the subagent, and SHALL count as one step.

#### Scenario: A resume
- **WHEN** the main conversation holds subagent `lister`'s start line, the agent's message `Asking it more.`, then a message entry for `lister` with the task `Now count them`
- **THEN** below `Asking it more.` the conversation shows a line `Messaged lister` with `Now count them` beneath it, and no spinner on it

#### Scenario: A resume without a task
- **WHEN** the main conversation holds a message entry for `lister` with no task
- **THEN** it shows a one-line `Messaged lister`

## ADDED Requirements

### Requirement: A call that messaged a subagent is its Messaged line
A completed tool call that names the subagent it messaged SHALL be drawn, in its own row, as that subagent's Messaged line with the call's message as its task, instead of its tool line, showing none of the call's status, result or details. A call that names none, hasn't completed (it runs, waits for approval, failed, or was left so by a stopped turn or an ended session), or whose newest answered permission request was refused or cancelled SHALL stay its tool line.

#### Scenario: Claude's SendMessage
- **WHEN** the main conversation holds the completed SendMessage call `call_5`, which names subagent `lister` with the message `Now count them`
- **THEN** `call_5`'s row reads `Messaged lister` with `Now count them` beneath it, and the conversation shows no SendMessage tool line

#### Scenario: Two messages to one subagent
- **WHEN** the agent messages `lister` in calls `call_5` and `call_6`, and resumes it once
- **THEN** each call's row is its own Messaged line, and no other Messaged line shows

#### Scenario: Two subagents of one name
- **WHEN** two subagents are named `twin`, the agent messages `twin` in call `call_5`, and resumes one of them with that message
- **THEN** the conversation shows `call_5`'s tool line and, below it, a line `Messaged twin`

#### Scenario: A call that fails
- **WHEN** the call `call_5`, which names `lister`, fails
- **THEN** `call_5`'s row is its tool line showing the failure

#### Scenario: Waiting for approval
- **WHEN** the agent asks permission for `call_5`, which names `lister`, and the user hasn't answered
- **THEN** no `Messaged lister` line shows, and once the user allows it and the call completes, `call_5`'s row is that line

#### Scenario: Refused or cancelled
- **WHEN** the user rejects the permission request of `call_5`, which names `lister`, or stops the turn while it waits
- **THEN** `call_5`'s row is its tool line with `Reject` or `Cancelled`, whatever status the agent gives it afterwards

#### Scenario: Stopped before it finished
- **WHEN** the turn is stopped, or the session ends, while `call_5`, which names `lister`, is still pending
- **THEN** `call_5`'s row stays its tool line

#### Scenario: Pressed
- **WHEN** the user presses `call_5`'s row drawn as a Messaged line for `lister`
- **THEN** the zone shows `lister`'s conversation

### Requirement: Subagents' entries and messages in the dump
The zone's dump SHALL print each subagent entry it holds as one entry line naming the subagent's number, its name, its state as the dump's child lines do and its task when it has one, marked `linked` when a call is linked to its subagent; each subagent message entry as one line naming the subagent's number, its name and the message's task when it has one; and, on the line of a tool call that names the subagent it messaged, that subagent's number and the message.

#### Scenario: An unlinked subagent
- **WHEN** the main conversation holds a subagent entry for subagent 1, `Explore`, running with the task `List files`, and the dump is taken
- **THEN** the dump's entries hold a line `subagent thread=1 name="Explore" state=running task="List files"`

#### Scenario: A linked subagent
- **WHEN** subagent 1, `tally`, with no task, completed and is linked to a call, and the dump is taken
- **THEN** the dump's entries hold a line `subagent thread=1 name="tally" state=completed linked`

#### Scenario: A message
- **WHEN** the main conversation holds a message entry for subagent 1, `lister`, with the task `Now count them`, and the dump is taken
- **THEN** the dump's entries hold a line `subagent-message thread=1 name="lister" task="Now count them"`

#### Scenario: A call that messaged a subagent
- **WHEN** the main conversation holds a SendMessage call naming subagent 1 with the message `Now count them`, and the dump is taken
- **THEN** the call's line holds `hint=message thread=1 message="Now count them"`

## REMOVED Requirements

### Requirement: A SendMessage call drawn as its Messaged line
**Reason**: The call names the subagent itself; "A call that messaged a subagent is its Messaged line" replaces it.
**Migration**: None.

### Requirement: A subagent entry in the dump
**Reason**: A message entry no longer has a name or a call of its own; "Subagents' entries and messages in the dump" replaces it.
**Migration**: None.
