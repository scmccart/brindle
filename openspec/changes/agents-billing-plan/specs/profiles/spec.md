# Spec Delta

## ADDED Requirements

### Requirement: An agent profile says how its agent is paid for
An agent profile SHALL accept `billing`, one of `auto`, `subscription` and `api`, `auto` by default. With `auto`, how the agent is paid for SHALL be what it reports of its login, and unknown when it reports nothing; with `subscription` or `api`, it SHALL be that, whatever the agent reports. Brindle SHALL NOT read environment variables or credential files to decide it.

#### Scenario: Automatic
- **WHEN** an agent profile sets no `billing` and its agent reports an API key login
- **THEN** its costs are counted as billed

#### Scenario: Set by the profile
- **WHEN** an agent profile sets `billing = "subscription"` and its agent reports nothing of its login
- **THEN** its costs are counted as subscription cost

#### Scenario: An API key in the environment
- **WHEN** an agent profile's environment sets `ANTHROPIC_API_KEY`, sets no `billing`, and its agent reports nothing of its login
- **THEN** its costs are counted as of unknown payment

### Requirement: A billing setting that isn't one
`billing` with a value other than `auto`, `subscription` or `api`, or on a terminal profile, SHALL be a config error naming the profile, and Brindle SHALL start with the default settings.

#### Scenario: Another value
- **WHEN** an agent profile named `Claude` sets `billing = "free"`
- **THEN** the config line reports that `billing` must be `auto`, `subscription` or `api`, naming `Claude`

#### Scenario: On a terminal profile
- **WHEN** a terminal profile named `Shell` sets `billing = "api"`
- **THEN** the config line reports that `billing` applies only to agent profiles, naming `Shell`
