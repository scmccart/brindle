## ADDED Requirements

### Requirement: An agent profile says whether its agent may run commands
An agent profile SHALL accept `terminals`, a boolean, `true` by default. While it is `true`, the profile's agent is offered the terminal server's terminal methods, so it can have commands run on its host as its user, outside any sandbox the agent applies itself; with `false` it is offered none. `terminals` on a terminal profile SHALL be a config error naming the profile.

#### Scenario: Terminals by default
- **WHEN** an agent profile sets no `terminals` and is opened
- **THEN** its agent is offered the terminal methods

#### Scenario: Terminals turned off
- **WHEN** an agent profile sets `terminals = false` and is opened
- **THEN** its agent is offered no terminal methods, and a `terminal/create` it sends is refused

#### Scenario: Terminals on a terminal profile
- **WHEN** a terminal profile named `Shell` sets `terminals = false`
- **THEN** the config line reports that `terminals` applies only to agent profiles, naming `Shell`, and Brindle starts with the default settings

#### Scenario: A continued conversation
- **WHEN** an agent profile sets `terminals = false`, its agent exits and the user continues the conversation
- **THEN** the agent started again is offered no terminal methods
