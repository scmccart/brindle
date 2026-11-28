## ADDED Requirements

### Requirement: Starting options of an agent profile
An agent profile SHALL be able to set `options`, a table naming the agent's session options (see `agent-sessions`) with string or `true`/`false` values, which each new conversation of the profile starts with. Another type SHALL be a config error at its line; over 32 entries, an empty key, or a key or string over 1 KiB or holding a control character, a config error naming the profile. On a terminal profile `options` SHALL be ignored, and the config line SHALL say so.

#### Scenario: Starting options
- **WHEN** an agent profile sets `options = { mode = "plan", model = "sonnet" }` and the user opens it
- **THEN** its agent session is started with the starting values `mode` `plan` and `model` `sonnet`

#### Scenario: A value of the wrong type
- **WHEN** an agent profile named `Agent` sets `options = { model = 3 }`
- **THEN** the config line reports an error at that `options` line, saying a value is a string or true/false, and Brindle starts with the default settings

#### Scenario: On a terminal profile
- **WHEN** a terminal profile named `work` sets `options = { mode = "plan" }`
- **THEN** the config loads, and the config line says `profile "work": options is ignored: only an agent profile takes it`

#### Scenario: Continued tabs
- **WHEN** an agent profile sets `options`, and the user continues one of its conversations
- **THEN** the agent session gets no starting values set
