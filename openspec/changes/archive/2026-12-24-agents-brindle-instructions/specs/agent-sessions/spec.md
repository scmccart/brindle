## ADDED Requirements

### Requirement: Brindle's instructions for an agent that takes them
When an agent's `initialize` answer has `agentCapabilities._meta.antigravity.systemPrompt.append` `true`, the server SHALL add Brindle's text to the agent's own instructions, as `_meta.antigravity.systemPrompt.append` of each `session/new`, `session/load`, and `session/resume`, beside any other `_meta`. The text SHALL say that the agent runs in Brindle, and ask it to keep its plan tool `update_steps` current. Any other agent SHALL get none, whatever its name.

#### Scenario: Antigravity starts
- **WHEN** a client starts a session with an agent that advertises the field
- **THEN** `session/new` carries `_meta.antigravity.systemPrompt` `{"append": "You are running in Brindle, a GUI client.\n- Track multi-step work with your plan tool (`update_steps`). Keep it current."}`

#### Scenario: Not advertised
- **WHEN** a client starts a session with Claude, with Codex, or with an agent that has Antigravity's name and doesn't advertise the field
- **THEN** `session/new` carries no such field

#### Scenario: Predictions off
- **WHEN** a client starts such a session with predicted prompts off
- **THEN** `_meta` holds both `claudeCode.options.promptSuggestions: false` and the text

#### Scenario: Continued and cleared
- **WHEN** such an agent's conversation is loaded, resumed, or cleared
- **THEN** that request carries the text

### Requirement: A start refused with Brindle's instructions
When an agent answers a start that carried Brindle's instructions with an error other than a login demand or a usage limit, the server SHALL send the same request once more without them, before anything else the refusal leads to, unless the agent had begun to replay the conversation. The second answer SHALL stand. A conversation opened that way SHALL get a notice of weight `detail` saying so. The next start SHALL carry them again. A core restart between the two SHALL change none of this.

#### Scenario: Refused, then opened
- **WHEN** an agent answers `session/new` with an error, and the second one, without the text, with a session
- **THEN** the agent is ready in that session, and the log holds one `detail` notice

#### Scenario: Refused twice
- **WHEN** the agent answers the second request with an error too
- **THEN** no third is sent to that process, and the second error does what a refusal without the instructions does: a start in a process of its own fails with that error's message

#### Scenario: A load that had begun
- **WHEN** an agent replays a message and then answers `session/load` with an error
- **THEN** the load isn't sent again, and the start fails

#### Scenario: A core restart
- **WHEN** a new core adopts the session while the first request is out, and the agent then refuses it
- **THEN** the request is sent once more without the text

### Requirement: What Brindle tells an agent can be found out
Each time the server sends an agent Brindle's instructions, it SHALL write one line to its log with the session and the text as sent. When a refused start is sent again without them, it SHALL write one with the session and the agent's error.

#### Scenario: In the log
- **WHEN** a session starts with an agent that takes the instructions
- **THEN** the core's log has one line that names the session and holds the text

#### Scenario: A refusal in the log
- **WHEN** an agent answers a start with the instructions with the error `unknown field`, and the start is sent again
- **THEN** the core's log has one line that names the session and holds `unknown field`

## MODIFIED Requirements

### Requirement: An agent that can't continue the conversation
When the agent started to continue a conversation offers neither `session/load` nor `session/resume`, or answers either with an error other than an authentication error and no other requirement has it asked again, the server SHALL record the agent as failed with a message saying so, send nothing more and hang it up, and the session SHALL then end as after a version mismatch. An authentication error SHALL leave the agent needing a login, as for `session/new`.

#### Scenario: Neither offered after an update
- **WHEN** a client continues an ended session and the agent started again offers neither `session/load` nor `session/resume`
- **THEN** the client receives the agent's state as failed, saying the agent can't continue conversations, then the session's exit, and the agent received no `session/new`

#### Scenario: Unknown conversation
- **WHEN** the agent answers `session/resume` with an error whose message is `no such session`
- **THEN** the agent's state is failed with a message saying the conversation couldn't be continued and showing `no such session`, then the session ends
