## ADDED Requirements

### Requirement: A command the server runs for an agent is shown in its tool call
When a tool call's content names a terminal the server runs for the agent, its row SHALL show that command's output as a command output block, labelled with the command line and directory, holding the output written before the tool call named it as well as after, and showing the exit status once the command exits.

#### Scenario: The command's output in its row
- **WHEN** an agent creates a terminal for `sh -c 'printf "one\ntwo\n"; exit 3'`, then sends a tool call whose content names that terminal
- **THEN** the tool call's row holds an output block labelled `sh -c printf "one\ntwo\n"; exit 3` with the text `one` and `two` and exit status 3

#### Scenario: Output written before the tool call
- **WHEN** a command the agent created prints a line before the agent sends the tool call that names its terminal
- **THEN** the row's output block holds that line
