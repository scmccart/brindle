## MODIFIED Requirements

### Requirement: Stopping a turn
While a turn or the agent's own turn runs, the prompt input's send button SHALL become a stop button. The stop button, escape in the prompt input and the `agent_cancel` action SHALL cancel the turn, or stop the agent's own turn. With neither running they SHALL do nothing but stop a send's uploads and forget a remembered enter (see "Escape with a remembered enter").

#### Scenario: Stop
- **WHEN** a turn is running and the user presses escape in the prompt input
- **THEN** the turn ends as cancelled, and the send button comes back

#### Scenario: Stop the agent's own turn
- **WHEN** the agent runs a turn of its own and the user presses the stop button once
- **THEN** the row reads `Stopping…` until the agent reports itself idle, then the send button comes back and the zone's status is `idle`

## ADDED Requirements

### Requirement: Stopping the agent's own turn again
While the agent's own turn is stopping, the stop button SHALL stay. Once it has been stopping for a second, the stop button, escape in the prompt input, and the `agent_cancel` action SHALL stop it again, which ends it whether or not the agent reports itself idle.

#### Scenario: The agent never reports itself idle
- **WHEN** the row has read `Stopping…` for the agent's own turn for two seconds and the user presses escape in the prompt input
- **THEN** the row goes, the send button comes back, the zone's status is `idle`, and a prompt sent next goes to the agent

### Requirement: A held key stops once
A key held down that stops a turn SHALL stop it once, whatever its repeats: they SHALL send nothing, also when the first press only closed a list or left a question's card.

#### Scenario: Escape held down
- **WHEN** the agent runs a turn of its own and the user holds escape in the prompt input for three seconds
- **THEN** the server gets one stop, and the row reads `Stopping…`
