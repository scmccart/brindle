## ADDED Requirements

### Requirement: A new conversation's starting options
An agent zone of a profile with starting options SHALL say the agent is starting until the server has set them, and SHALL show the agent's options as each answer changes them. A first prompt from `brindle agent -p` SHALL be sent only after they are set, with the options they set. A starting option the agent doesn't offer, and one it refuses, SHALL show as a warning notice in the conversation, and SHALL NOT keep the first prompt from being sent.

#### Scenario: A first prompt after the options
- **WHEN** the user runs `brindle agent Agent -p hi`, and profile `Agent` sets `options = { mode = "plan" }`
- **THEN** the agent receives the request setting its mode to `plan` before the prompt `hi`, the zone shows the mode `plan` and the notice `Mode: Plan`, and the conversation shows the user message `hi`

#### Scenario: An option the agent doesn't offer
- **WHEN** profile `Agent` sets `options = { speed = "fast" }`, which its agent doesn't offer, and the user runs `brindle agent Agent -p hi`
- **THEN** the conversation shows a warning notice that the starting option `speed` isn't one the agent offers, and then the user message `hi`
