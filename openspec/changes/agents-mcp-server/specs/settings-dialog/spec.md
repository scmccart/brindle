# Spec Delta

## ADDED Requirements

### Requirement: The Brindle tools switch
For an agent profile the editor SHALL show a "Brindle tools" switch, on unless the profile says otherwise, with a note that it lets the agent show files in the conversation. A terminal profile's editor SHALL NOT show it.

#### Scenario: Turned off
- **WHEN** the user turns "Brindle tools" off for agent profile `Codex` and saves
- **THEN** the config file's `Codex` profile holds `brindle_tools = false`, and turning it back on and saving removes the key

#### Scenario: A terminal profile
- **WHEN** the user edits a terminal profile
- **THEN** the editor shows no "Brindle tools" switch
