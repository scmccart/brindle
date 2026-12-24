# Spec Delta

## ADDED Requirements

### Requirement: An agent profile says whether its agents get Brindle's tools
An agent profile SHALL accept `brindle_tools`, a boolean, `true` by default. With `false`, its sessions SHALL be given no MCP server by Brindle. A change SHALL apply to each agent started and each conversation continued afterwards, on this computer and on remotes. `brindle_tools` on a terminal profile SHALL be a config error naming the profile.

#### Scenario: On by default
- **WHEN** an agent profile sets no `brindle_tools` and a zone of it is opened
- **THEN** its agent is given Brindle's MCP server

#### Scenario: Turned off
- **WHEN** an agent profile sets `brindle_tools = false` and a zone of it is opened
- **THEN** its agent's `session/new` names no MCP servers

#### Scenario: Two profiles
- **WHEN** profile `Claude` sets nothing and profile `Work` sets `brindle_tools = false`
- **THEN** zones of `Claude` get the server and zones of `Work` don't

#### Scenario: On a terminal profile
- **WHEN** a terminal profile named `Shell` sets `brindle_tools = false`
- **THEN** the config line reports that `brindle_tools` applies only to agent profiles, naming `Shell`, and Brindle starts with the default settings
