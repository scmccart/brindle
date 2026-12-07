## ADDED Requirements

### Requirement: The transcript says the start's stage
While its agent starts, the server SHALL tell attached clients the start's stage as part of the starting agent state: launching the agent, until it answers `initialize`; opening a new conversation, once `session/new` is sent; continuing one, once `session/resume` or `session/load` is sent; or setting option values before ready, once the first is sent. A launching state SHALL encode as it did before stages existed. The stage SHALL be in every replay and SHALL survive core restarts and upgrades.

#### Scenario: A new conversation's stages
- **WHEN** a client starts an agent session with the starting value `mode` `plan`, and the agent answers `initialize`, then `session/new` with mode `default`, then the request setting the mode
- **THEN** the client receives the agent's state as starting while launching, then starting while opening the conversation, then starting while setting option values, then ready, in that order

#### Scenario: A continue's stages
- **WHEN** a client continues an ended agent session, and the agent started again offers `session/resume`
- **THEN** the client receives the agent's state as starting while launching, then starting while continuing the conversation, then ready

#### Scenario: Encoded as before
- **WHEN** a protocol 4 client decodes the starting agent state while launching
- **THEN** its encoding is the same as before start stages existed

#### Scenario: Across a restart
- **WHEN** the core is killed with SIGKILL after sending `session/new`, and a client attaches the session once a new core has adopted it
- **THEN** the replay says the agent is starting while opening the conversation, and the agent's answer is then read as before the restart

### Requirement: Prompts while the agent starts
A prompt sent while the agent starts, from its spawn until it is ready (through `initialize`, a choice of conversation, the start or continue of its conversation, the option values set before ready, and a restart after a login), SHALL wait in the queue slot, and attached clients SHALL be told. The server SHALL send it as the first turn as soon as the agent is ready. While it waits, a further prompt SHALL be refused with an error saying a prompt is already queued.

#### Scenario: Prompt while launching
- **WHEN** a client sends a prompt before the agent has answered `initialize`, and the agent then answers `initialize` and `session/new`
- **THEN** the client is told the prompt is waiting, the agent receives `session/prompt` only after answering `session/new`, and the client is then told the slot is empty and sees it as a user message

#### Scenario: Second prompt while the agent starts
- **WHEN** a prompt is waiting while the agent starts, and a client sends another
- **THEN** it gets an error saying a prompt is already queued, and the waiting prompt is unchanged

#### Scenario: Waiting across a restart
- **WHEN** a prompt is waiting while the agent starts, the core is killed with SIGKILL before the agent answers `session/new`, a new core adopts the session, and the agent then answers
- **THEN** the agent receives the prompt once, after its answer to `session/new`

## MODIFIED Requirements

### Requirement: A queue of one prompt
A prompt sent during a turn SHALL wait in the session's queue slot, and attached clients SHALL be told. Only when the turn ends with stop reason `end_turn` and the agent ready SHALL the server send it as the next turn. While the slot holds a prompt and a turn runs, a further prompt SHALL be refused with an error saying a prompt is already queued. A prompt over 256 KiB of UTF-8 SHALL be refused with an error saying why.

#### Scenario: Prompt during a turn
- **WHEN** a client sends a second prompt while the first turn is running, and the first turn ends with `end_turn`
- **THEN** the client is told the second prompt is waiting, the agent receives it only after answering the first, and the client is then told the slot is empty and sees it as a user message

#### Scenario: Third prompt
- **WHEN** a client sends a third prompt while a turn is running and a prompt is waiting
- **THEN** it gets an error saying a prompt is already queued, and the waiting prompt and the agent are unchanged

#### Scenario: Prompt before ready
- **WHEN** a client sends a prompt before the agent has answered `initialize`, and the agent then answers `initialize` and `session/new`
- **THEN** the client is told the prompt is waiting, the agent receives `session/prompt` only after answering `session/new`, and the client is then told the slot is empty and sees it as a user message

#### Scenario: Oversized prompt
- **WHEN** a client sends a prompt of 300 KiB
- **THEN** it gets an error naming the 256 KiB limit, and nothing is added to the log or queued

### Requirement: A prompt that isn't sent is held
When the turn a prompt waits for ends any other way than `end_turn` (cancelled, failed, or another stop reason), when the agent stops being ready or its start ends before it is ready, or when a restart loses the turn's end, the server SHALL keep the prompt in the slot as held, with the reason, and tell attached clients. It SHALL NOT send a held prompt on its own. A held prompt SHALL be in every replay and SHALL survive detaches, core restarts and upgrades.

#### Scenario: A failed turn holds it
- **WHEN** a prompt is waiting and the agent answers the running prompt with a JSON-RPC error
- **THEN** the client is told the prompt is held because the turn failed, with its text, and the agent never receives it

#### Scenario: Another stop reason holds it
- **WHEN** a prompt is waiting and the turn ends with stop reason `max_tokens`
- **THEN** the prompt is held with that stop reason, and the agent receives nothing more

#### Scenario: Held while detached
- **WHEN** a client detaches mid-turn with a prompt waiting, the turn fails, and a client attaches the session later
- **THEN** the replay shows the prompt held with its text, and the agent never received it

#### Scenario: Agent stops with a prompt waiting
- **WHEN** a prompt is waiting and the agent exits before its turn ends
- **THEN** the client is told the prompt is held because the agent stopped, then the agent's exit

#### Scenario: A start that ends with a prompt waiting
- **WHEN** a prompt is waiting while the agent starts, and the agent exits before answering `session/new`
- **THEN** the client is told the prompt is held because the agent stopped, then the agent's exit, and the agent never receives it

### Requirement: Prompts while a login is needed
While the agent needs a login or is logging in, prompts and resends SHALL be refused with an error saying so. A prompt whose turn failed with `-32000` SHALL end its turn as failed and SHALL never be sent again by the server. A prompt waiting at a prompt's demand SHALL be held because a login is needed, and once the agent is ready again the client SHALL be able to send it again or discard it. A prompt waiting while the agent started SHALL stay waiting through its start's login.

#### Scenario: Held prompt after a login
- **WHEN** the agent answered a prompt with `-32000` while another prompt was waiting, and the client logs in successfully
- **THEN** the held prompt stays held, the agent has received neither prompt again, and a resend of the held prompt sends it as a new turn

#### Scenario: Prompt while a login is needed
- **WHEN** the agent answered `session/new` with `-32000` and message `run agent login`, and the client sends a prompt
- **THEN** it gets an error saying the agent needs a login, nothing is queued, and the session's activity is `error`

#### Scenario: Prompt while logging in
- **WHEN** the client sends a prompt while the agent is logging in
- **THEN** it gets an error saying the agent is logging in, and nothing is queued

#### Scenario: Waiting through a start's login
- **WHEN** a prompt is waiting while the agent starts, the agent answers `session/new` with `-32000`, the client logs in, and the agent answers the next `session/new`
- **THEN** the prompt stays waiting through the login, and the agent receives it once, after its answer to the second `session/new`

### Requirement: An agent session can start by choosing
A client SHALL be able to start an agent session that, once its agent has answered `initialize`, starts no conversation and waits for a choice, its state saying it is choosing. A client attached to it SHALL then be able to choose one of the agent's conversations by its id, which the server SHALL continue in the session's directory as it continues any conversation, or to choose a new one, which the server SHALL start. A choice made when the session isn't choosing SHALL be refused with an error.

#### Scenario: Waiting for a choice
- **WHEN** a client starts an agent session that is to choose, and its agent answers `initialize`
- **THEN** the agent receives no `session/new`, and attached clients are told the agent is choosing

#### Scenario: A conversation chosen
- **WHEN** a client then chooses the conversation `s7`, and the agent offers `session/resume`
- **THEN** the agent receives `session/resume` for `s7` in the session's directory, and the session becomes ready with that conversation

#### Scenario: Chosen with a replay
- **WHEN** the agent offers only `session/load` and a client chooses `s7`
- **THEN** the session's log holds the conversation as the agent replays it, after a notice that it continues an earlier conversation

#### Scenario: A new conversation chosen
- **WHEN** a client chooses a new conversation
- **THEN** the agent receives `session/new`, and the session becomes ready as a newly started one does

#### Scenario: A prompt before the choice
- **WHEN** a client sends a prompt to a session that is choosing, then chooses a new conversation
- **THEN** the client is told the prompt is waiting, and the agent receives `session/new`, then the prompt

#### Scenario: A choice out of turn
- **WHEN** a client chooses a conversation in a session whose agent is already ready
- **THEN** it gets an error saying the session isn't choosing

#### Scenario: Across a restart
- **WHEN** a session is choosing, the core restarts, and a client attaches the session
- **THEN** the replay says the agent is choosing, and a choice is carried out

### Requirement: A new conversation starts with its starting values
A client starting an agent session SHALL be able to give starting values for its session options, each an option and a text or on/off value. When the agent answers `session/new`, the server SHALL set them one at a time before the agent is ready: model options first, then the rest in the order given. A value equal to the current one SHALL send nothing. Until the last is answered or skipped, option changes SHALL be refused as not ready, and prompts SHALL wait.

#### Scenario: Set before ready
- **WHEN** a client starts an agent session with the values `mode` `plan` and `model` `sonnet`, and the agent answers `session/new` with mode `default` and model `opus`
- **THEN** the agent receives a request setting the model to `sonnet`, then, once that is answered, one setting the mode to `plan`, and only after that answer does the client receive the agent's state as ready, with both values current

#### Scenario: A prompt while they are set
- **WHEN** a client sends a prompt before the agent has answered the last starting value
- **THEN** the client is told the prompt is waiting, and the agent receives it only after answering the last starting value

#### Scenario: Already current
- **WHEN** a starting value names the option's current value
- **THEN** the agent receives no request for it

#### Scenario: Each against the options as they are
- **WHEN** the agent's answer to the model's set drops its `fast` option, and a starting value names `fast`
- **THEN** the value for `fast` is said to be one the agent doesn't offer, and no request for it is sent

### Requirement: A continued conversation gets its option values back
When the agent answers `session/resume` or `session/load` of the session's own conversation, the server SHALL compare each option value the conversation kept with the agent's options, and SHALL set back each that differs, one at a time, before the agent is ready. A kept value that is current SHALL send nothing. Until the last is answered or skipped, option changes SHALL be refused as not ready, and prompts SHALL wait.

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
- **THEN** the client is told the prompt is waiting, and the agent receives it only after answering the last value set back

### Requirement: Prompt attachments are bounded
The server SHALL refuse, with an error saying why, a prompt with more than 8 attachments or more than 8 MiB of images, an attachment over 5 MiB, and an attachment that would bring what the session keeps over 64 MiB; nothing of a refused prompt SHALL be added to the log, queued or kept. An attachment's name and a link's path SHALL have their control characters replaced as prompt text has; a kept text SHALL be kept exactly as it was sent.

#### Scenario: Too many
- **WHEN** a client sends a prompt with 9 attachments
- **THEN** it gets an error naming the limit of 8, and the agent receives nothing

#### Scenario: A text that is too long
- **WHEN** a client starts sending a text attachment of 6 MiB
- **THEN** it gets an error naming the 5 MiB limit before any of the text is sent

#### Scenario: The store is full
- **WHEN** a session keeps 64 MiB of attachments and a client attaches more
- **THEN** it gets an error saying how much the conversation's attachments hold

#### Scenario: A refused prompt keeps nothing
- **WHEN** a client attaches a text and its prompt is then refused because the agent needs a login
- **THEN** no file for that text remains

#### Scenario: Too many image bytes
- **WHEN** a client sends a prompt naming three images of 3 MiB each
- **THEN** it gets an error naming the 8 MiB limit for a prompt's images, and the agent receives nothing

#### Scenario: Kept as sent
- **WHEN** a client attaches a text holding a tab, a carriage return and an escape character, and reads it back
- **THEN** it receives those same bytes
