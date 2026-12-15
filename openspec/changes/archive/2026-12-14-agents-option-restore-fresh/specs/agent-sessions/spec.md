## ADDED Requirements

### Requirement: A client brings a conversation's values to a new session
A client starting an agent session that continues a conversation, or choosing one in a choosing session, SHALL be able to give the values that conversation last had, each an option id, its name, an exact value and that value's name. When the agent answers the continue, the server SHALL set back each that differs, as for a continue in the conversation's own session (see "A continued conversation gets its option values back").

#### Scenario: Continued in a new session
- **WHEN** a client starts an agent session continuing conversation `s1` with the values model `sonnet` and mode `plan`, and the agent answers `session/resume` with model `opus` and mode `default`
- **THEN** the agent receives a request setting the model to `sonnet`, then one setting the mode to `plan`, and only then does the client receive the agent's state as ready

#### Scenario: Chosen in a choosing session
- **WHEN** a client chooses conversation `s1` in a choosing session with the value model `sonnet`, and the agent answers `session/load` with model `opus`
- **THEN** the agent receives a request setting the model to `sonnet` before the agent is ready

#### Scenario: Kept by the agent
- **WHEN** a client brings the mode `plan` for `s1`, and the agent answers `session/load` with mode `plan`
- **THEN** the agent receives no request to set an option

#### Scenario: A new conversation
- **WHEN** a client in a choosing session chooses a new conversation and gives values
- **THEN** the choice is refused with an error saying values belong to a continued conversation, and the session keeps choosing

### Requirement: A value brought back is said
Each value a client brought that the server sets back SHALL add an info notice once the agent's answer makes it current, naming the option and the value and saying it is the value the client last had. A brought value the agent no longer offers, or refuses, SHALL be said as a kept value's is.

#### Scenario: The model brought back
- **WHEN** a client brought the model `sonnet`, named `Sonnet`, and the continuing agent accepts it set back
- **THEN** the log gets a notice that the conversation's Model was set back to Sonnet, as Brindle last had it

### Requirement: Brought values are bounded
A start or a choice SHALL be refused, with an error naming the limit and nothing started or chosen, when it brings more than 32 values, an empty option id, an id or value over 1 KiB, a name over 256 bytes, or text holding a control character.

#### Scenario: Too many
- **WHEN** a client starts an agent session continuing `s1` with 33 brought values
- **THEN** it gets an error saying a conversation brings at most 32 values, and no session is listed

### Requirement: Brought values survive core restarts
Values a client brought and not yet set back SHALL survive a core restart and an upgrade, as a continued conversation's kept values do: the agent's answer after the restart SHALL be read as before it, and the rest set back.

#### Scenario: Restart before the answer
- **WHEN** a client starts a session continuing `s1` with the model `sonnet`, the core restarts before the agent answers `session/load`, and the agent answers with `opus` once the new core has adopted the session
- **THEN** the agent receives a request setting the model to `sonnet`

## REMOVED Requirements

### Requirement: A continue into a new session sets nothing back
**Reason**: A continue into a new session now sets back the values its client brings (see "A client brings a conversation's values to a new session").
**Migration**: None: a client that brings no values gets what this requirement said, nothing set back.
