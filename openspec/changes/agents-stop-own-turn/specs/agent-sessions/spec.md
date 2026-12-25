## MODIFIED Requirements

### Requirement: Cancelling the agent's own turn
A cancel while the agent's own turn runs SHALL hold a waiting prompt, send `session/cancel` with no prompt out, answer each pending permission request `cancelled` and each waiting form `cancel` and record those outcomes, and make the agent's own turn stopping until the agent reports itself idle or the client cancels again. A clear while it runs SHALL cancel it so, then send `session/new` without waiting.

#### Scenario: Cancel during the agent's own turn
- **WHEN** the agent runs a turn of its own, with no prompt out, and the client cancels
- **THEN** the agent receives `session/cancel`, the agent's own turn is stopping, and it ends when the agent reports itself idle, with no stop reason

## ADDED Requirements

### Requirement: A second cancel ends the agent's own turn
A cancel while the agent's own turn is stopping and no turn of a prompt runs SHALL do what the first did, `session/cancel` included, and SHALL end the agent's own turn at once, without the agent's word. A message that the turn was being stopped for SHALL then be sent. What the agent reports later SHALL count as it does while the agent's own turn is idle.

#### Scenario: An agent that never goes idle
- **WHEN** the agent runs a turn of its own, takes a `session/cancel`, and reports nothing more, and the client cancels again and then sends `next`
- **THEN** the agent has received a second `session/cancel`, the agent's own turn has ended, and the agent receives `next`

#### Scenario: A prompt sent while it stops
- **WHEN** the agent's own turn is stopping, the client sends `next`, and then cancels
- **THEN** the agent's own turn ends, and `next` is held because the user stopped the turn
