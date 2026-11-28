## ADDED Requirements

### Requirement: A new conversation starts with its starting values
A client starting an agent session SHALL be able to give starting values for its session options, each an option and a text or on/off value. When the agent answers `session/new`, the server SHALL set them one at a time before the agent is ready: model options first, then the rest in the order given. A value equal to the current one SHALL send nothing. Until the last is answered or skipped, prompts and option changes SHALL be refused as not ready.

#### Scenario: Set before ready
- **WHEN** a client starts an agent session with the values `mode` `plan` and `model` `sonnet`, and the agent answers `session/new` with mode `default` and model `opus`
- **THEN** the agent receives a request setting the model to `sonnet`, then, once that is answered, one setting the mode to `plan`, and only after that answer does the client receive the agent's state as ready, with both values current

#### Scenario: A prompt while they are set
- **WHEN** a client sends a prompt before the agent has answered the last starting value
- **THEN** it gets an error saying the agent isn't ready, and the agent receives no prompt

#### Scenario: Already current
- **WHEN** a starting value names the option's current value
- **THEN** the agent receives no request for it

#### Scenario: Each against the options as they are
- **WHEN** the agent's answer to the model's set drops its `fast` option, and a starting value names `fast`
- **THEN** the value for `fast` is said to be one the agent doesn't offer, and no request for it is sent

### Requirement: How a starting value names an option and a choice
A starting value's option SHALL be the first option of that category when it names a category (`mode`, `model`, `model_config`, `thought_level`, ignoring case), else the option with that id, else the option with that name ignoring case. A text SHALL match the choice with that value, else the choice with that name ignoring case, else with that value ignoring case. An on/off value SHALL match an on/off option, or a choice named or valued `on`/`off` or `true`/`false`.

#### Scenario: By category
- **WHEN** a starting value names `thought_level` with `high`, and the agent's option `effort` has category thinking level and a choice `high`
- **THEN** the agent is asked to set `effort` to `high`

#### Scenario: A choice by its name
- **WHEN** a starting value names `mode` with `plan`, and the agent's mode choices are valued by URL with the names `Agent`, `Plan` and `Autopilot`
- **THEN** the agent is asked to set its mode to the choice named `Plan`

#### Scenario: On for a two-choice option
- **WHEN** a starting value names `fast` with on, and the agent's `fast` option is a choice of `off` and `on`
- **THEN** the agent is asked to set `fast` to `on`

#### Scenario: A toggle
- **WHEN** a starting value names `Fast mode` with the text `on`, and the agent offers an on/off option named `Fast mode`
- **THEN** the agent is asked to turn it on

### Requirement: A starting value that can't be set is said
A starting value that names no option the agent offers, or a choice the option doesn't list, SHALL send nothing and add a warning notice to the log naming it. A set the agent refuses SHALL add the notice an option change the agent refuses adds. Neither SHALL stop the other values or keep the agent from becoming ready.

#### Scenario: No such option
- **WHEN** a starting value names `speed`, and the agent offers no option of that category, id or name
- **THEN** the log gets a notice saying the starting option `speed` isn't one the agent offers, and the agent becomes ready

#### Scenario: No such choice
- **WHEN** a starting value names `model` with `gpt`, which the model option doesn't list
- **THEN** the agent receives no request for the model, and the log gets a notice saying the starting value `gpt` for `Model` isn't one the agent offers

#### Scenario: The agent refuses one
- **WHEN** the agent answers the model's set with an error `not available on this plan`, and a mode value follows
- **THEN** the log gets a notice that the agent didn't change the model, the mode is still set, and the agent becomes ready

### Requirement: Starting values are for new conversations
Starting values SHALL be set only when the session's conversation is started by `session/new`, including a new conversation chosen in a choosing session and a `session/new` made again after a login. A conversation continued by `session/resume` or `session/load` SHALL NOT get them, and once any conversation of the session is ready they SHALL NOT be set again.

#### Scenario: After a login
- **WHEN** a session with starting values gets `-32000` from `session/new`, the client logs in, and the agent then answers `session/new`
- **THEN** the starting values are set before the agent is ready

#### Scenario: Continued
- **WHEN** a session with starting values continues a conversation by `session/resume`
- **THEN** the agent receives no request to set an option, and becomes ready

#### Scenario: Not again on a continue
- **WHEN** a session's starting values were set, its agent exits, and its conversation is continued
- **THEN** the agent receives no request to set an option

### Requirement: Starting values are bounded
A start SHALL be refused, with an error naming the limit and nothing started, when it gives more than 32 starting values, or a value whose option is empty, or an option name or text over 1 KiB or holding a control character.

#### Scenario: Too many
- **WHEN** a client starts an agent session with 33 starting values
- **THEN** it gets an error saying a session takes at most 32 starting values, and no session is listed

### Requirement: Starting values survive core restarts
The starting values not yet set, and a set of one awaiting the agent's answer, SHALL survive a core restart and an upgrade: the agent's answer after the restart SHALL be read as before it, and the rest set. When the answer is lost with the agent's output, the log SHALL get a notice naming the option, and the next value SHALL be set.

#### Scenario: Restart while one is set
- **WHEN** the core restarts after asking the agent to set the model, and the agent answers once the new core has adopted the session
- **THEN** the model is current, the mode value is then set, and the agent becomes ready
