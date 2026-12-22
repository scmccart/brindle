## MODIFIED Requirements

### Requirement: Conversation commands in the palette
The command palette SHALL list `Agent Conversations…` while an agent zone has focus, and `Continue Agent Conversation…` in every pane while the config has an agent profile. Neither SHALL have a default key. The command that continues the conversation of a zone whose agent stopped SHALL be named `Restart Agent and Continue`, and the palette SHALL list it only in a zone whose agent stopped with a conversation it can continue.

#### Scenario: In a shell
- **WHEN** a shell has focus, the config has an agent profile, and the user opens the command palette
- **THEN** it lists "Continue Agent Conversation…" and not "Agent Conversations…"

#### Scenario: In an agent zone
- **WHEN** an agent zone has focus and the user opens the command palette
- **THEN** it lists "Agent Conversations…" and "Continue Agent Conversation…"

#### Scenario: No agent profile
- **WHEN** the config has no agent profile
- **THEN** the palette lists neither

#### Scenario: A stopped agent's own conversation
- **WHEN** an agent zone's agent exited with a conversation it can continue, and the user opens the command palette
- **THEN** it lists "Restart Agent and Continue", which starts the agent again and continues that zone's conversation

#### Scenario: A running agent
- **WHEN** an agent zone's agent is ready or working, and the user opens the command palette
- **THEN** it doesn't list "Restart Agent and Continue"

#### Scenario: The old name
- **WHEN** an agent zone's agent exited with a conversation it can continue, and the user types `continue` in the command palette
- **THEN** "Restart Agent and Continue" is among the commands listed
