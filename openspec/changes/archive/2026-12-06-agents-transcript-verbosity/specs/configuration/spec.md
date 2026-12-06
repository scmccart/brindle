## ADDED Requirements

### Requirement: Agent transcript setting
The `[agent]` table SHALL accept `transcript`, one of `quiet`, `normal` or `verbose`, defaulting to `normal`. Any other value SHALL be a config error, reported as every other config error is.

#### Scenario: Default
- **WHEN** the config has no `transcript` key
- **THEN** agent zones draw notices as `normal` says

#### Scenario: Unknown value
- **WHEN** the config has `[agent] transcript = "loud"`
- **THEN** Brindle reports the config error naming `transcript` and its allowed values
