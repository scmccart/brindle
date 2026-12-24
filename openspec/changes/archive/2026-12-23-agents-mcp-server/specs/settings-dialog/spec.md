# Spec Delta

## ADDED Requirements

### Requirement: The Brindle tools switch
For an agent profile the editor SHALL show a "Brindle tools" switch, on unless the profile says otherwise, with a note that it lets the agent show files in the conversation.

#### Scenario: Turned off
- **WHEN** the user turns "Brindle tools" off for agent profile `Codex` and saves
- **THEN** the config file's `Codex` profile holds `brindle_tools = false`, and turning it back on and saving removes the key

### Requirement: An agent profile's command and attachments directory
An agent profile's command field SHALL say that an agent profile needs a command, where a terminal profile's says that blank means the user's shell. Its remote's attachments directory SHALL be edited in the Remotes section, not in the profile's editor.

#### Scenario: The command field
- **WHEN** the user edits an agent profile, then a terminal profile
- **THEN** the first's command field says that a command is needed, and the second's that blank means the user's shell

## MODIFIED Requirements

### Requirement: Agent profile fields
For an agent profile the editor SHALL also edit its starting options, whether its agent may run commands, whether its zones share an agent process, whether its agent gets Brindle's tools, and how its agent is paid for. A terminal profile's editor SHALL show none of the agent's fields.

#### Scenario: Agent profile fields
- **WHEN** the user edits a local agent profile
- **THEN** the editor shows its name, remote, command, arguments, directory, environment, starting options, "Run commands", "Share agent process", "Brindle tools", "Billing", theme, font size and default, and no Type field

#### Scenario: Terminal profile fields
- **WHEN** the user edits a terminal profile
- **THEN** the editor shows no starting options, no "Run commands" switch, no "Share agent process" switch, no "Brindle tools" switch, no "Billing" choice and no Attachments field

#### Scenario: Sharing turned off
- **WHEN** the user turns "Share agent process" off for agent profile `Codex` and saves
- **THEN** the config file's `Codex` profile holds `share_process = false`, and turning it back on and saving removes the key
