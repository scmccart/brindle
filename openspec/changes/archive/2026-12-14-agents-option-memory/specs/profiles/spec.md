## ADDED Requirements

### Requirement: An agent profile can remember the options chosen in it
An agent profile SHALL accept `remember_options`, a boolean, `false` by default. While it is `true`, each new conversation of the profile SHALL start with the option values last chosen in the profile's conversations, over the profile's `options` for the same key, ignoring ASCII case. A `brindle agent -o` value SHALL win over both. Another type SHALL be a config error at its line; on a terminal profile the key SHALL be ignored, and the config line SHALL say so.

#### Scenario: The last model chosen
- **WHEN** profile `Claude` sets `remember_options = true` and `options = { model = "sonnet" }`, the user changes the model to `opus` in one of its conversations and the agent shows `opus` current, and the user then opens a new tab of `Claude`
- **THEN** its agent session is started with the starting value `model` `opus`

#### Scenario: Off by default
- **WHEN** profile `Claude` sets no `remember_options`, the user changes the model to `opus` in one of its conversations, and then opens a new tab of `Claude`
- **THEN** its agent session is started with the profile's starting values alone

#### Scenario: The command line wins
- **WHEN** profile `Claude` remembers the model `opus`, and the user runs `brindle agent Claude -o model=haiku`
- **THEN** its agent session is started with the starting value `model` `haiku`

#### Scenario: On a terminal profile
- **WHEN** a terminal profile named `work` sets `remember_options = true`
- **THEN** the config loads, and the config line says `profile "work": remember_options is ignored: only an agent profile takes it`

### Requirement: What an agent profile remembers
A remembering profile SHALL remember a value only when the person changed it in one of the profile's zones in this Brindle and the agent then showed it current. Changes the agent made itself, starting values, values set back on a continue or carried by a clear, and changes from another client SHALL NOT be remembered. The values SHALL be this machine's, kept across restarts, and SHALL follow a rename made in the settings dialog.

#### Scenario: The agent's own change
- **WHEN** profile `Claude` remembers its options, and the agent changes its own mode to `plan` in a conversation
- **THEN** a new tab of `Claude` gets no starting value for the mode from that change

#### Scenario: A refused change
- **WHEN** the user sets the model to `opus` in a remembering profile's zone, and the agent refuses it
- **THEN** a new tab of the profile gets no starting value `model` `opus`

#### Scenario: Renamed in the settings dialog
- **WHEN** profile `Claude` remembers the model `opus`, and the user renames it to `Claude Code` in the settings dialog
- **THEN** a new tab of `Claude Code` is started with the starting value `model` `opus`

#### Scenario: Continued conversations
- **WHEN** profile `Claude` remembers the mode `plan`, and the user continues one of its conversations whose mode was `default`
- **THEN** the continued conversation gets no starting value from the remembered mode
