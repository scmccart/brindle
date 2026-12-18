# Spec Delta

## ADDED Requirements

### Requirement: A subagent's start line
A subagent entry SHALL be drawn, while no call is linked to its subagent, as a line with the `bot` icon titled with the subagent's name: running while the subagent runs or waits, saying `waiting for approval` while it waits; once it ends, plain when it completed, in the error state saying `failed` when it failed, and plain saying `cancelled`, `disconnected` or the end's own name otherwise. The line SHALL NOT show the subagent's task.

#### Scenario: Running
- **WHEN** the main conversation holds a subagent entry for subagent `Explore`, which runs and no call is linked to
- **THEN** the conversation shows a line with the `bot` icon reading `Explore`, in the running state

#### Scenario: Waiting
- **WHEN** subagent `Explore`'s conversation holds a pending permission request
- **THEN** `Explore`'s start line is in the running state and says `waiting for approval`

#### Scenario: Failed
- **WHEN** subagent `Explore` ends failed
- **THEN** its start line is in the error state and says `failed`

#### Scenario: Codex's placeholder task
- **WHEN** the agent announces subagent `List files` with the task `Delegated task for List files`
- **THEN** its start line reads `List files`, and `Delegated task for List files` shows nowhere on it

### Requirement: A press on a subagent's start line
A press on a subagent's start line SHALL show the subagent's conversation. When the subagent's log is gone, the press SHALL leave the shown conversation as it is and the zone SHALL say the subagent's conversation was too long to keep. The line SHALL add no keyboard stop: Next Subagent and Previous Subagent reach the subagent from the keyboard.

#### Scenario: Opened from its start line
- **WHEN** the user presses subagent `Explore`'s start line in the main conversation
- **THEN** the zone shows `Explore`'s conversation, and Back to Main Conversation shows the main one again

#### Scenario: A gone log
- **WHEN** subagent `Explore`'s log is gone and the user presses its start line
- **THEN** the main conversation stays shown, and the zone says `Explore`'s conversation was too long to keep

### Requirement: A linked subagent has one line
Once a call is linked to a subagent, the subagent's entry SHALL draw nothing and SHALL NOT be a step, so the linked call's line is the subagent's only line in its parent's conversation.

#### Scenario: A forked skill through the Skill tool
- **WHEN** the main conversation holds the Skill call `call_2`, then a subagent entry for the forked skill `tally`, and `tally` is linked to `call_2`
- **THEN** the conversation shows `call_2`'s line with the `bot` icon and no start line for `tally`

#### Scenario: Before the link
- **WHEN** the agent announced `tally` after the Skill call `call_2` and `tally` has sent nothing yet
- **THEN** the conversation shows `call_2`'s own line and `tally`'s start line

### Requirement: A step group holding a running subagent stays live
A step group holding a subagent's start line, or the line of a call linked to a subagent, SHALL stay live (open, its summary line the working row) while that subagent runs or waits, also after its turn ended, and SHALL be over once the subagent ends. A subagent's start line SHALL count as one step of its group's `Took N steps` and never as a failed one.

#### Scenario: A background subagent
- **WHEN** the agent starts subagent `Explore`, runs `echo done`, and answers the prompt `end_turn` while `Explore` still runs
- **THEN** the group holding `Explore`'s start line and `echo done`'s line is open with a spinner, and once `Explore` ends its summary line reads `Took 2 steps`

#### Scenario: A failed subagent
- **WHEN** a finished group holds a subagent's start line whose subagent failed and a completed tool call
- **THEN** its summary line reads `Took 2 steps`

### Requirement: A subagent entry in the dump
The zone's dump SHALL print each subagent entry it holds as one entry line naming the subagent's number, its name and its state as the dump's child lines do, marked `linked` when a call is linked to its subagent.

#### Scenario: An unlinked subagent
- **WHEN** the main conversation holds a subagent entry for subagent 1, `Explore`, running, and the dump is taken
- **THEN** the dump's entries hold a line `subagent thread=1 name="Explore" state=running`

#### Scenario: A linked subagent
- **WHEN** subagent 1, `tally`, completed and is linked to a call, and the dump is taken
- **THEN** the dump's entries hold a line `subagent thread=1 name="tally" state=completed linked`

## MODIFIED Requirements

### Requirement: Step groups
An agent zone SHALL group each run of two or more consecutive steps of one turn into a step group: a summary line with the run's steps under it, indented after a border line. A step is a tool call's line, a thought, a relayed text's line, a subagent's start line, a permission request or a commentary message that is a step (requirement "Commentary in a step group"); any other entry, or the turn's end, SHALL end a run. A run of one step SHALL be drawn as that step alone once the run is over.

#### Scenario: Grouped while working
- **WHEN** during a working turn the agent reports `Read main.rs` as completed and `Run cargo test` as in progress
- **THEN** the conversation shows a summary line with both tool lines under it, indented

#### Scenario: One step
- **WHEN** a turn's only step is a thought, followed by the agent's message
- **THEN** the thought is drawn alone, with no summary line

#### Scenario: Text between steps
- **WHEN** the agent reads two files, writes `Found it.`, then edits a file and runs a command
- **THEN** the conversation shows a group of the two reads, `Found it.`, then a group of the edit and the command

#### Scenario: Commentary between steps
- **WHEN** the agent writes `I'll read it.` as commentary, reads a file, writes `Now the fix.` as commentary, edits the file, then writes its final answer `Fixed.`
- **THEN** the conversation shows one group holding the two commentary messages and the two tool lines in order, then `Fixed.` below it

#### Scenario: Two subagents started at once
- **WHEN** the agent starts subagents `List txt files` and `List md files` in one message, then writes its answer once both have ended
- **THEN** the conversation shows a group `Took 2 steps` holding both start lines, then the answer

### Requirement: A subagent no call is linked to
A subagent no call is linked to SHALL have its start line in its parent's conversation, at the place the agent announced it, and SHALL also be reached from the background-work menu and Next Subagent.

#### Scenario: A subagent no call is linked to
- **WHEN** subagent `Explore` runs and no call in the main conversation is linked to it
- **THEN** the main conversation shows `Explore`'s start line, and the background-work menu lists it
