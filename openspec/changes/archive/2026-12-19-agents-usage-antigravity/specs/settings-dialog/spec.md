# Spec Delta

## ADDED Requirements

### Requirement: Usage section reads Antigravity profiles' limits
The section's ask for fresh limits SHALL name each Antigravity agent profile that targets the host, whether or not a zone of it is open. A profile whose read failed SHALL show why and when, under its last reported limits or alone when it has none.

#### Scenario: No zone open
- **WHEN** the config has agent profile `Antigravity` with command `agy`, no zone of it is open, and the user opens "Usage"
- **THEN** the section shows that profile's groups and windows as `agy usage` read them on this machine

#### Scenario: A failed read
- **WHEN** the read of profile `Antigravity` failed with `retrieving quota summary: failed to retrieve user quota summary`
- **THEN** the section shows under that profile that its limits couldn't be read, with that reason and the time
