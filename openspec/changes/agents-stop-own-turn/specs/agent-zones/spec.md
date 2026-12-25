## ADDED Requirements

### Requirement: Stopping the agent's own turn again
While the agent's own turn is stopping, the stop button SHALL stay, and the stop button, escape in the prompt input, and the `agent_cancel` action SHALL stop it again, which ends it whether or not the agent reports itself idle.

#### Scenario: The agent never reports itself idle
- **WHEN** the row reads `Stopping…` for the agent's own turn and the user presses escape in the prompt input
- **THEN** the row goes, the send button comes back, the zone's status is `idle`, and a prompt sent next goes to the agent
