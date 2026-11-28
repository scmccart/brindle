## ADDED Requirements

### Requirement: Starting options of an agent profile
An agent profile SHALL be able to set `options`, a table whose keys name the agent's session options (by category, id or name, see `agent-sessions`) and whose values are strings or `true`/`false`; each new conversation of the profile starts with them. A value of another type, more than 32 entries, or an empty key, or a key or string over 1 KiB, SHALL be a config error naming the profile. On a terminal profile `options` SHALL be ignored, and the config line SHALL say so.

#### Scenario: Starting options
- **WHEN** an agent profile sets `options = { mode = "plan", model = "sonnet" }` and the user opens it
- **THEN** its agent session is started with the starting values `mode` `plan` and `model` `sonnet`

#### Scenario: A value of the wrong type
- **WHEN** an agent profile named `Agent` sets `options = { model = 3 }`
- **THEN** the config line reports an error for the profile `Agent`'s `options`, saying a value is a string or true/false, and Brindle starts with the default settings

#### Scenario: On a terminal profile
- **WHEN** a terminal profile named `work` sets `options = { mode = "plan" }`
- **THEN** the config loads, and the config line says `profile "work": options is ignored: only an agent profile takes it`

#### Scenario: Continued tabs
- **WHEN** an agent profile sets `options`, and the user continues one of its conversations
- **THEN** the agent session gets no starting values set
