# Spec Delta

## MODIFIED Requirements

### Requirement: Conversation commands in the palette
The command palette SHALL list `Agent Sessions…` while an agent zone has focus, and `Continue Agent Session…` in every pane while the config has an agent profile. Neither SHALL have a default key. The command that continues the session of a zone whose agent stopped SHALL be named `Continue This Session`.

#### Scenario: In a shell
- **WHEN** a shell has focus, the config has an agent profile, and the user opens the command palette
- **THEN** it lists "Continue Agent Session…" and not "Agent Sessions…"

#### Scenario: In an agent zone
- **WHEN** an agent zone has focus and the user opens the command palette
- **THEN** it lists "Agent Sessions…" and "Continue Agent Session…"

#### Scenario: No agent profile
- **WHEN** the config has no agent profile
- **THEN** the palette lists neither

#### Scenario: A stopped agent's own conversation
- **WHEN** an agent zone's agent exited with a session it can continue, and the user opens the command palette
- **THEN** it lists "Continue This Session", which continues that zone's session
