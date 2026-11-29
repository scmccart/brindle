## ADDED Requirements

### Requirement: A continued conversation gets its option values back
When the agent answers `session/resume` or `session/load` of the session's own conversation, the server SHALL compare each option value the conversation kept with the agent's options, and SHALL set back each that differs, one at a time, before the agent is ready. A kept value that is current SHALL send nothing. Until the last is answered or skipped, prompts and option changes SHALL be refused as not ready.

#### Scenario: A resume that forgets the model and the mode
- **WHEN** a conversation's model was `sonnet` and its mode `plan`, its agent exits, it is continued, and the new agent answers `session/resume` with the model `opus` and the mode `default`
- **THEN** the agent receives a request setting the model to `sonnet`, then, once that is answered, one setting the mode to `plan`, and only after that answer does the client receive the agent's state as ready, with both values current

#### Scenario: A load that keeps them
- **WHEN** a conversation's model was `sonnet` and its mode `plan`, and the agent continuing it answers `session/load` with both
- **THEN** the agent receives no request to set an option, and becomes ready

#### Scenario: Only what was lost
- **WHEN** the continued agent answers with the mode `plan` kept and the model `opus`
- **THEN** the agent receives one request, setting the model to `sonnet`

#### Scenario: A prompt while they are set back
- **WHEN** a client sends a prompt before the agent has answered the last value set back
- **THEN** it gets an error saying the agent isn't ready, and the agent receives no prompt

### Requirement: The order a continued conversation's values are set back in
The values a continued conversation gets back SHALL be set model options first, then the rest in the order the conversation had them, each compared with the options as the previous answer left them.

#### Scenario: The model first
- **WHEN** a conversation's mode `plan` and model `sonnet` are both to be set back, and the mode comes first among its options
- **THEN** the agent receives the model's set first

#### Scenario: Set back by the model's answer
- **WHEN** the continued agent's answer to the model's set also moves the option `effort` back to the value the conversation had
- **THEN** the agent receives no request for `effort`

### Requirement: A value set back is said
Each value the server sets back on a continue SHALL add an info notice to the log once the agent's answer makes it current, naming the option and the value.

#### Scenario: The model set back
- **WHEN** the continued agent forgot the conversation's model `sonnet`, named `Sonnet`, and accepts it set back
- **THEN** the log gets a notice that the agent didn't keep the conversation's Model, which was set back to Sonnet

### Requirement: A conversation keeps its option values
A conversation SHALL keep each option's current value as last in effect while it was open: from the answer that opened it, a set's answer, and the agent's updates once it was ready. The kept values SHALL outlast the agent's stop, and a new conversation's answer SHALL replace them.

#### Scenario: The agent's own change is kept
- **WHEN** the agent changes its own mode to `plan` during the conversation, exits, and the continued agent answers with the mode `default`
- **THEN** the agent receives a request setting the mode to `plan`

#### Scenario: A new conversation's own
- **WHEN** a session's conversation had the mode `plan`, and a new conversation started in the same session answers with the mode `default`
- **THEN** a continue of the new conversation by an agent answering `default` gets no request to set the mode

### Requirement: Values an agent reports in passing aren't kept
Values the agent reports before it has answered the request that starts or continues the conversation, a load's replay included, SHALL NOT be kept, and a choice option's current value that is none of its choices SHALL NOT replace a kept value.

#### Scenario: An empty value during a load
- **WHEN** a conversation's mode was `plan`, and the agent continuing it sends an update with the mode's current value empty during its `session/load` replay, then one with `plan`, and answers with `plan`
- **THEN** the agent receives no request to set an option, and the log gets no notice about the mode

#### Scenario: An empty value while ready
- **WHEN** the agent reports the mode's current value empty while the conversation is open, its agent then exits, and the continued agent answers with the mode `plan` the conversation had before
- **THEN** the agent receives no request to set the mode

### Requirement: A continue into a new session sets nothing back
A conversation continued into a new session has no kept values, and SHALL get none set back.

#### Scenario: In a new session
- **WHEN** a client starts an agent session continuing a conversation the server no longer has, and the agent answers with its own values
- **THEN** the agent receives no request to set an option

### Requirement: A kept value the agent no longer offers is said
A kept value whose option the agent no longer offers, or whose choice the option no longer lists, SHALL send nothing and add a warning notice to the log naming the option and the value. A set the agent refuses SHALL add the notice an option change the agent refuses adds. Neither SHALL stop the other values or keep the agent from becoming ready. A mode option whose value differs from the kept one once the rest are set back SHALL add the mode notice.

#### Scenario: A choice no longer offered
- **WHEN** a conversation's model was `opus`, and the continued agent's model option lists only `sonnet` and `haiku`
- **THEN** the log gets a warning notice that the conversation's model was `Opus` but the agent no longer offers that choice, no request for the model is sent, and the agent becomes ready

#### Scenario: An option no longer offered
- **WHEN** a conversation had the option `Fast mode` on, and the continued agent offers no option with its id
- **THEN** the log gets a warning notice that the conversation's `Fast mode` was on but the agent no longer offers that option

#### Scenario: The agent refuses the mode
- **WHEN** the continued agent answers the mode's set with an error `plan mode is off`
- **THEN** the log gets a notice that the agent didn't change the mode to `Plan`, then the notice `Mode: Default`, and the agent becomes ready in the mode `default`

### Requirement: Kept values survive core restarts
A conversation's kept values, the values not yet set back, and a set awaiting the agent's answer SHALL survive a core restart and an upgrade: the agent's answer after the restart SHALL be read as before it, and the rest set back. When the answer is lost with the agent's output, the log SHALL get a notice naming the option, and the next value SHALL be set back. When the agent stops before all are set back, the next continue SHALL set them back again.

#### Scenario: A core restart while the agent is stopped
- **WHEN** a conversation's model was `sonnet`, its agent exits, the core restarts, and the conversation is continued by an agent answering with the model `opus`
- **THEN** the agent receives a request setting the model to `sonnet`

#### Scenario: A core restart while one is set back
- **WHEN** the core restarts after asking the continued agent to set the model back, and the agent answers once the new core has adopted the session
- **THEN** the model is current, the mode is then set back, and the agent becomes ready

## MODIFIED Requirements

### Requirement: Starting values are for new conversations
Starting values SHALL be set only when the session's conversation is started by `session/new`, including a new conversation chosen in a choosing session and a `session/new` made again after a login. A conversation continued by `session/resume` or `session/load` SHALL NOT get them, and once any conversation of the session is ready they SHALL NOT be set again. A continued conversation gets its own kept values back instead (see "A continued conversation gets its option values back").

#### Scenario: After a login
- **WHEN** a session with starting values gets `-32000` from `session/new`, the client logs in, and the agent then answers `session/new`
- **THEN** the starting values are set before the agent is ready

#### Scenario: Continued
- **WHEN** a session with starting values continues a conversation by `session/resume`
- **THEN** the agent receives no request setting an option to a starting value, and becomes ready

#### Scenario: Not again on a continue
- **WHEN** a session's starting values were set, its agent exits, and its conversation is continued by an agent that answers with the values the conversation had
- **THEN** the agent receives no request to set an option

### Requirement: A change of mode is recorded
When an option of category mode gets a different current value, the server SHALL add a notice to the log naming the new mode, whether a client or the agent changed it. The first options a session's first agent gives SHALL add none, and other categories SHALL add none. When a later agent in the session starts in a mode other than the one the conversation last had, the server SHALL set the kept mode back without a notice, and SHALL add the notice only when the mode stays different. While a continued conversation's values are set back, the changes they make SHALL add no mode notice.

#### Scenario: The user changes the mode
- **WHEN** a client sets the mode option to the choice named `Plan` and the agent confirms it
- **THEN** the conversation gets a notice `Mode: Plan`

#### Scenario: The agent changes its own mode
- **WHEN** the agent reports its options with the mode `Accept edits` current, with no client having asked
- **THEN** the conversation gets a notice `Mode: Accept edits`

#### Scenario: The model changes
- **WHEN** the model option's current value changes
- **THEN** no notice is added

#### Scenario: Continued in another mode
- **WHEN** a session's mode was `Plan`, its agent exits, and the continued agent starts in the mode `Default` and accepts the mode `Plan` set back
- **THEN** no mode notice is added, and the mode is `Plan`

#### Scenario: Continued in another mode that stays
- **WHEN** a session's mode was `Plan`, its agent exits, and the continued agent starts in the mode `Default` and refuses the mode `Plan` set back
- **THEN** the conversation gets a notice `Mode: Default`

#### Scenario: Continued in the same mode
- **WHEN** a session's mode was `Plan`, its agent exits, and the continued agent starts in `Plan`
- **THEN** no mode notice is added
