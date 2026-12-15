## MODIFIED Requirements

### Requirement: Agent profile fields
For an agent profile the editor SHALL also edit its starting options, whether its agent may run commands, whether its zones share an agent process, and, on a remote target, the remote's attachments directory. Its command field SHALL say that an agent profile needs a command, where a terminal profile's says that blank means the user's shell. A terminal profile's editor SHALL show none of the agent's fields.

#### Scenario: Agent profile fields
- **WHEN** the user edits a local agent profile
- **THEN** the editor shows its name, remote, command, arguments, directory, environment, starting options, "Run commands", "Share agent process", theme, font size and default, and no Type field

#### Scenario: Terminal profile fields
- **WHEN** the user edits a terminal profile
- **THEN** the editor shows no starting options, no "Run commands" switch, no "Share agent process" switch and no Attachments field

#### Scenario: Sharing turned off
- **WHEN** the user turns "Share agent process" off for agent profile `Codex` and saves
- **THEN** the config file's `Codex` profile holds `share_process = false`, and turning it back on and saving removes the key
