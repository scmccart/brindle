# Spec Delta

## MODIFIED Requirements

### Requirement: Step groups
An agent zone SHALL group each run of two or more consecutive steps of one turn into a step group: a summary line with the run's steps under it, indented after a border line. A step is a tool call's line, a thought, a relayed text's line, a permission request or a commentary message that is a step (requirement "Commentary in a step group"); any other entry, or the turn's end, SHALL end a run. A run of one step SHALL be drawn as that step alone once the run is over.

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

## ADDED Requirements

### Requirement: Commentary in a step group
An agent message whose phase is commentary SHALL be a step while its turn is working, and, once the turn is over, when an agent message of its turn with another phase, or none, follows it.

#### Scenario: While it streams
- **WHEN** during a working turn the agent streams `Let me check the tests.` as commentary
- **THEN** it is drawn inside the turn's step group, as a step line

#### Scenario: Closed with its group
- **WHEN** the turn's only steps are that commentary and the tool call, the turn ends with the final answer `All green.`, and the user leaves the group closed
- **THEN** the commentary isn't shown, the group's summary line reads `Took 2 steps`, and `All green.` is drawn as an agent message below the group

### Requirement: A commentary step's line
A commentary step SHALL be one trace line: a `message-square` icon and the commentary's text cut to one line, each run of line breaks a space, growing as the text streams. A pointer press on the line SHALL open the whole text in the zone's sheet, in place of any sheet open, as a relayed text's line does. The line SHALL add no keyboard stop.

#### Scenario: A long commentary
- **WHEN** a commentary step's text is two paragraphs, longer than the zone is wide
- **THEN** its line shows the start of the text on one line, cut at its end

#### Scenario: Opened
- **WHEN** a tool call's sheet is open and the user presses the commentary's line
- **THEN** the sheet shows the commentary's whole text

### Requirement: Commentary that ends its turn
A commentary message after which its turn ended with no agent message of another phase or none SHALL be drawn as an agent message, outside any step group, so a turn never hides its last words.

#### Scenario: A cancelled turn
- **WHEN** the agent writes `Running the migration now.` as commentary, and the user stops the turn before any other message
- **THEN** `Running the migration now.` is drawn as an agent message after the turn's step group

### Requirement: A command that sets an option
A prompt that is an agent's command that sets an option, alone on its line after any whitespace, SHALL be carried out by Brindle as that option's change, even while a turn runs, and SHALL NOT be sent to the agent, queued or added to the conversation. It SHALL set the command's value, or its reset value when the option already holds the value. Zone commands SHALL keep their precedence over it.

#### Scenario: Plan mode on
- **WHEN** Codex offers `/plan`, which sets `collaboration_mode` to `plan` with the reset value `default`, the option holds `default`, and the user sends `/plan`
- **THEN** the agent is asked to set `collaboration_mode` to `plan`, receives no prompt, and the conversation has no user message `/plan`

#### Scenario: Plan mode off
- **WHEN** the option holds `plan` and the user sends `/plan`
- **THEN** the agent is asked to set `collaboration_mode` to `default`

### Requirement: A command whose option can't be set is sent
A command that sets an option the session doesn't have, or a value that isn't among that option's choices, SHALL be sent to the agent as any agent command is, and SHALL show no badge in the slash list.

#### Scenario: No such option
- **WHEN** the agent offers `/plan` setting `collaboration_mode`, but the session has no option `collaboration_mode`
- **THEN** sending `/plan` sends the prompt `/plan` to the agent

#### Scenario: No such choice
- **WHEN** the agent offers `/plan` setting `collaboration_mode` to `plan`, and that option's choices are `default` and `pair`
- **THEN** sending `/plan` sends the prompt `/plan` to the agent

### Requirement: Text after a command that sets an option
Text after a command that sets an option SHALL NOT be sent anywhere: the prompt input SHALL keep it and say the command takes nothing after it.

#### Scenario: Text after it
- **WHEN** the user types `/plan the migration` and presses enter
- **THEN** nothing is sent, the text stays, and the prompt input says `/plan` takes nothing after it

### Requirement: A command that sets an option in the slash list
In the slash command list, a command that sets an option SHALL show the badge `On` while the option holds the command's value, and no badge otherwise. Its name, hint and description SHALL be the agent's.

#### Scenario: On
- **WHEN** the collaboration mode is `plan` and the user types `/pl`
- **THEN** the list shows `/plan` with the agent's description and the badge `On`

#### Scenario: Off
- **WHEN** the collaboration mode is `default` and the user types `/pl`
- **THEN** the list shows `/plan` with no badge
