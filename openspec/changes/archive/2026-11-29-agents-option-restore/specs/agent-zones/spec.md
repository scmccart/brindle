## ADDED Requirements

### Requirement: A continued conversation's options
An agent zone whose conversation is continued SHALL say the agent is starting until the server has set back the option values the continued agent didn't keep, and SHALL show the agent's options as each answer changes them, ending with the conversation's values. Each value set back SHALL show as an info notice in the conversation, and a value the agent no longer offers as a warning notice.

#### Scenario: Continue conversation with the model and mode set back
- **WHEN** the user chose the model `Sonnet` and the mode `Plan` in an agent zone, the agent exited, the user pressed Continue conversation, and the continued agent answers with the model `Opus` and the mode `Default`
- **THEN** the agent receives the request setting the model to `sonnet`, then the one setting the mode to `plan`, the zone's options show the model `sonnet` and the mode `plan` once it is ready, and the conversation shows a notice that the agent didn't keep the conversation's Model, which was set back to Sonnet
