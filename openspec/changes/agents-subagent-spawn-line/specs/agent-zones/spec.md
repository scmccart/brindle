# Spec Delta

## ADDED Requirements

### Requirement: A subagent's start line
A subagent entry SHALL be drawn, while no call is linked to its subagent, as a line with the `bot` icon titled with the subagent's name: running while the subagent runs or waits and the session can still report on it, saying `running` while it runs and `waiting for approval` while it waits; once it ends, plain when it completed, in the error state saying `failed` when it failed, and plain saying `cancelled`, `disconnected` or the end's own name otherwise.

#### Scenario: Running
- **WHEN** the main conversation holds a subagent entry for subagent `Explore`, which runs and no call is linked to
- **THEN** the conversation shows a line with the `bot` icon reading `Explore`, in the running state and saying `running`

#### Scenario: Running, and the session is gone
- **WHEN** the session is lost while subagent `Explore`'s record still reads running
- **THEN** its start line is plain and says nothing, and says `running` again if a respawned session finds it running

#### Scenario: Waiting
- **WHEN** subagent `Explore`'s conversation holds a pending permission request
- **THEN** `Explore`'s start line is in the running state and says `waiting for approval`

#### Scenario: Failed
- **WHEN** subagent `Explore` ends failed
- **THEN** its start line is in the error state and says `failed`

### Requirement: A subagent's task on its start line
A subagent's start line SHALL show beneath its title the subagent's task exactly as the agent last sent it, up to its first line break, cut to the line's width. A subagent with no task SHALL have no second line. The zone SHALL NOT supply, change or leave out a task the agent sent.

#### Scenario: Claude's task
- **WHEN** the agent announces subagent `Explore` with the task `List the files in src`
- **THEN** its start line reads `Explore` with `List the files in src` beneath it

#### Scenario: Codex's placeholder task
- **WHEN** the agent announces subagent `List files` with the task `Delegated task for List files`
- **THEN** its start line reads `List files` with `Delegated task for List files` beneath it

#### Scenario: No task
- **WHEN** the agent announces subagent `Explore` with no task
- **THEN** its start line is one line reading `Explore`

#### Scenario: Resumed with a new task
- **WHEN** subagent `lister` ended, and the agent resumes it under a generation id named `List files in directory` with the task `Now count them`
- **THEN** its start line reads `lister`, in the running state, with `Now count them` beneath it

### Requirement: A line where a subagent was messaged
A subagent message entry SHALL be drawn as a line with the `bot` icon reading `Messaged NAME`, `NAME` the name that resume sent, with the task it sent beneath it under the start line's rule, and no task line when it sent none. The line SHALL show no state of the subagent, SHALL be drawn whether or not a call is linked to the subagent, and SHALL count as one step. It SHALL be drawn at the entry's place unless the entry names a call the conversation holds that has not failed.

#### Scenario: A resume
- **WHEN** the main conversation holds subagent `lister`'s start line, the agent's message `Asking it more.`, then a message entry for `lister` with the name `List files in directory` and the task `Now count them`
- **THEN** below `Asking it more.` the conversation shows a line `Messaged List files in directory` with `Now count them` beneath it, and no spinner on it, while the start line still reads `lister`

#### Scenario: A resume without a task
- **WHEN** the main conversation holds a message entry for `lister` with the name `lister` and no task
- **THEN** it shows a one-line `Messaged lister`

### Requirement: A SendMessage call drawn as its Messaged line
A call that a subagent message entry names SHALL be drawn, in its own row, as that entry's Messaged line instead of its tool line, showing none of the call's status, result or details, unless the call failed, and the entry SHALL then draw nothing and not be a step. A call that failed SHALL stay its tool line, with its failure, and the entry SHALL be drawn at its own place. Each such call SHALL be its own Messaged line. A call no entry names SHALL stay its tool line.

#### Scenario: Claude's SendMessage
- **WHEN** the main conversation holds the SendMessage call `call_5`, then a message entry for `lister` with the name `List files in directory`, the task `Now count them` and the call `call_5`
- **THEN** `call_5`'s row reads `Messaged List files in directory` with `Now count them` beneath it, and the conversation shows no SendMessage tool line and no other Messaged line

#### Scenario: Two messages to one subagent
- **WHEN** the main conversation holds SendMessage calls `call_5` and `call_6`, each named by a message entry for `lister`
- **THEN** each call's row is its own Messaged line, and `lister`'s start line still reads `lister`

#### Scenario: No matching call
- **WHEN** the main conversation holds the SendMessage call `call_5`, then a message entry for `lister` that names no call
- **THEN** the conversation shows `call_5`'s tool line and, below it, the Messaged line

#### Scenario: A call that fails
- **WHEN** the main conversation holds the SendMessage call `call_5` named by a message entry for `lister`, and `call_5` fails
- **THEN** `call_5`'s row is its tool line showing the failure, and the Messaged line is drawn at the entry's place

#### Scenario: Its call in an older page
- **WHEN** the zone holds a message entry naming `call_5` but not yet the older entries `call_5` is in, and the user then fetches them
- **THEN** the Messaged line is drawn at the entry's place, and once they are fetched in `call_5`'s row alone

#### Scenario: Pressed
- **WHEN** the user presses `call_5`'s row drawn as a Messaged line for `lister`
- **THEN** the zone shows `lister`'s conversation

### Requirement: A press on a subagent's start or Messaged line
A press on a subagent's start line or on a line where it was messaged SHALL show the subagent's conversation, also after the subagent ended or the conversation was rewound. Neither line SHALL add a keyboard stop: Next Subagent and Previous Subagent reach the subagent from the keyboard.

#### Scenario: Opened from its start line
- **WHEN** the user presses subagent `Explore`'s start line in the main conversation
- **THEN** the zone shows `Explore`'s conversation, and Back to Main Conversation shows the main one again

#### Scenario: Opened from a Messaged line
- **WHEN** the user presses a line `Messaged Explore` that a resume of subagent `Explore` added in the main conversation
- **THEN** the zone shows `Explore`'s conversation

#### Scenario: After a rewind
- **WHEN** the conversation was rewound to a message after subagent `Explore`'s start line, and the user presses the line
- **THEN** the zone shows `Explore`'s conversation as it was kept

### Requirement: A linked subagent has one line
Once a call is linked to a subagent, the subagent's entry SHALL draw nothing and SHALL NOT be a step, so the linked call's line is the subagent's only start line in its parent's conversation.

#### Scenario: A forked skill through the Skill tool
- **WHEN** the main conversation holds the Skill call `call_2`, then a subagent entry for the forked skill `tally`, and `tally` is linked to `call_2`
- **THEN** the conversation shows `call_2`'s line with the `bot` icon and no start line for `tally`

#### Scenario: Before the link
- **WHEN** the agent announced `tally` after the Skill call `call_2` and `tally` has sent nothing yet
- **THEN** the conversation shows `call_2`'s own line and `tally`'s start line

### Requirement: A step group holding a running subagent stays live
A step group holding a subagent's start line, or the line of a call linked to a subagent, SHALL stay live (open, its summary line `Working…` with a spinner) while that subagent runs or waits, also after its turn ended, and SHALL be over once the subagent ends or the session can no longer report on it. A line where a subagent was messaged SHALL NOT keep its group live. A subagent's line SHALL count as one step of its group's `Took N steps` and never as a failed one.

#### Scenario: A background subagent
- **WHEN** the agent starts subagent `Explore`, runs `echo done`, and answers the prompt `end_turn` while `Explore` still runs
- **THEN** the group holding `Explore`'s start line and `echo done`'s line is open with a spinner, and once `Explore` ends its summary line reads `Took 2 steps`

#### Scenario: A failed subagent
- **WHEN** a finished group holds a subagent's start line whose subagent failed and a completed tool call
- **THEN** its summary line reads `Took 2 steps`

#### Scenario: The session is gone
- **WHEN** a group is live by a running subagent and the session is then lost, broken, or exits while the subagent's record still reads running
- **THEN** the group reads as over, nothing spins, and the zone asks for no motion; and a subagent's own conversation shown then has no working row

#### Scenario: The session comes back
- **WHEN** a respawned session finds the subagent still running
- **THEN** its group is live again with a spinner

#### Scenario: A Messaged line
- **WHEN** a later turn messages subagent `Explore`, runs `echo done`, and ends `end_turn` while `Explore` still runs
- **THEN** that turn's group holding `Messaged Explore` and `echo done`'s line is over, with the summary line `Took 2 steps`

### Requirement: A group held live by a subagent is not the working row
A step group held live by a running subagent SHALL stand for the conversation's working row only while it is the newest run of a working turn. Held live anywhere else, it SHALL NOT: the working row SHALL end the conversation as usual, and the group SHALL NOT take the agent's own turn's words.

#### Scenario: Not the working row elsewhere
- **WHEN** subagent `Explore` still runs, the agent wrote text after its start line, or its turn ended and a new prompt's turn is working with no step yet
- **THEN** the earlier group stays `Working…` and open, and the working row ends the conversation

#### Scenario: Not the agent's own turn
- **WHEN** subagent `Explore` still runs, the turn ended, the agent wrote text after its start line, and the agent's own turn begins
- **THEN** the earlier group's summary line still reads `Working…`, not the profile's name, and the working row for the agent's own turn ends the conversation

### Requirement: A subagent entry in the dump
The zone's dump SHALL print each subagent entry it holds as one entry line naming the subagent's number, its name, its state as the dump's child lines do and its task when it has one, marked `linked` when a call is linked to its subagent; and each subagent message entry as one line naming the subagent's number, the name its resume sent, the message's task when it has one, and the call it names when it names one.

#### Scenario: An unlinked subagent
- **WHEN** the main conversation holds a subagent entry for subagent 1, `Explore`, running with the task `List files`, and the dump is taken
- **THEN** the dump's entries hold a line `subagent thread=1 name="Explore" state=running task="List files"`

#### Scenario: A linked subagent
- **WHEN** subagent 1, `tally`, with no task, completed and is linked to a call, and the dump is taken
- **THEN** the dump's entries hold a line `subagent thread=1 name="tally" state=completed linked`

#### Scenario: A message
- **WHEN** the main conversation holds a message entry for subagent 1, `lister`, with the name `List files in directory` and the task `Now count them`, and the dump is taken
- **THEN** the dump's entries hold a line `subagent-message thread=1 name="List files in directory" task="Now count them"`

#### Scenario: A message naming its call
- **WHEN** the main conversation holds a message entry for subagent 1 with the name `lister`, no task and call entry 5, and the dump is taken
- **THEN** the dump's entries hold a line `subagent-message thread=1 name="lister" call=5`

## MODIFIED Requirements

### Requirement: Motion only while an agent works
Spinners and shimmering text SHALL advance in steps, at most 10 a second, from one clock for the whole window. The clock SHALL run only while some agent zone of the window is working, starting, or loading earlier messages, or while the conversation an agent zone shows has a step group whose summary spins because a running subagent holds it live, and SHALL NOT wake or redraw the window when none is. A group that is only waiting for a person SHALL NOT want the clock.

#### Scenario: Stops at the end of the turn
- **WHEN** the only working agent zone's turn ends and no subagent runs
- **THEN** the window's motion clock stops, and nothing in the window moves until an agent works again

#### Scenario: One clock for many zones
- **WHEN** two agent zones in different tabs are working
- **THEN** the window redraws for motion at most 10 times a second, not once per zone

#### Scenario: Loading earlier messages
- **WHEN** an idle agent zone's "Earlier messages" item is loading, and the page then arrives
- **THEN** the item's spinner turns while it loads, and the window's motion clock stops once the page is shown

#### Scenario: While the agent starts
- **WHEN** an agent zone shows its start's steps, and its agent then becomes ready
- **THEN** the running step's spinner turns while the agent starts, and the window's motion clock stops once the agent is ready, with no turn running

#### Scenario: A background subagent after its turn
- **WHEN** a subagent's start line holds its group live and the turn ends while the subagent runs, or waits for approval
- **THEN** the group's spinner and the line's shimmer keep turning, and the window's motion clock stops once the subagent ends

### Requirement: Stepping through tool calls from the keyboard
The `agent_previous_tool_call` and `agent_next_tool_call` actions SHALL open tool calls' sheets from the keyboard: with no tool call's sheet open, Previous Tool Call SHALL open the newest call that has a detail; with one open, each SHALL show the call before or after it that has a detail, staying put at either end. A call drawn as a Messaged line has no sheet, so neither action SHALL stop at it. The command palette SHALL list both while an agent zone is active, and neither in a terminal zone.

#### Scenario: The newest call
- **WHEN** an agent zone has three tool calls with details, no sheet is open, and the user runs Previous Tool Call
- **THEN** the sheet opens on the third call

#### Scenario: Stepping back
- **WHEN** the third call's sheet is open and the user runs Previous Tool Call twice
- **THEN** the sheet shows the first call, and running it again leaves it there

#### Scenario: A call drawn as a Messaged line
- **WHEN** the newest call with a detail is a SendMessage call drawn as a Messaged line, and the user runs Previous Tool Call
- **THEN** the sheet opens on the newest call before it that is drawn as a tool line

#### Scenario: Not in a terminal
- **WHEN** a terminal zone is active and the user opens the command palette
- **THEN** neither Previous Tool Call nor Next Tool Call is listed


### Requirement: Step groups
An agent zone SHALL group each run of two or more consecutive steps of one turn into a step group: a summary line with the run's steps under it, indented after a border line. A step is a tool call's line, a thought, a relayed text's line, a subagent's line, a permission request or a commentary message that is a step (requirement "Commentary in a step group"); any other entry, or the turn's end, SHALL end a run. A run of one step SHALL be drawn as that step alone once the run is over.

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
A subagent no call is linked to SHALL have its start line in its parent's conversation, at the place the agent announced it, and SHALL also be reached from the conversation menu and Next Subagent.

#### Scenario: A subagent no call is linked to
- **WHEN** subagent `Explore` runs and no call in the main conversation is linked to it
- **THEN** the main conversation shows `Explore`'s start line, and the conversation menu lists it

### Requirement: A subagent's tool line
A tool call a subagent is linked to, or that the agent marks as a subagent's, SHALL be drawn with the `bot` icon. While the subagent it started runs or waits and the session can report on it, the line SHALL show the running state, whatever the call's own status, saying `running` or `waiting for approval`; otherwise it SHALL show the call's own status, saying `failed` or `cancelled` when the subagent did.

#### Scenario: A background subagent's line
- **WHEN** the Agent call `call_1` started subagent `Explore`, its own status is completed, and `Explore` still runs
- **THEN** `call_1`'s line shows the running state and says `running`

#### Scenario: A forked skill's line
- **WHEN** the Skill call `call_2` is linked to the forked skill `tally`, which still runs
- **THEN** `call_2`'s line has the `bot` icon, shows the running state and says `running`

#### Scenario: The session is gone
- **WHEN** the session is lost while the Agent call `call_1`'s subagent `Explore` still reads running
- **THEN** `call_1`'s line shows the call's own status and says nothing
