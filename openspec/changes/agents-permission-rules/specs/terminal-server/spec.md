## ADDED Requirements

### Requirement: The core says whether it takes permission rules
When a client connects with client protocol 4, the core SHALL say in its answer whether it takes permission rules. A client SHALL send rules, and a pause of them, only to a core that said so. A core speaking an older protocol SHALL say nothing of them.

#### Scenario: A core that takes them
- **WHEN** a client that speaks protocols 1 to 4 connects to a core of this release
- **THEN** the core's answer says it takes permission rules

#### Scenario: A core that doesn't
- **WHEN** a client whose config has rules starts an agent on a core whose answer doesn't say it takes them
- **THEN** the start carries no rules, the agent runs, and each permission request waits for the user

#### Scenario: Another client's session
- **WHEN** a client sends rules for an agent session that another client has attached
- **THEN** it gets an error, and the session's rules don't change
