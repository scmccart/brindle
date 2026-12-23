# Spec Delta

## ADDED Requirements

### Requirement: A waiting prompt can be sent now
On protocol 4, when the server's welcome says it can, a client SHALL be able to ask that the waiting prompt be sent now, with its attachments: into the running turn when the agent advertises `_session/steering`, else after stopping the turn. The slot SHALL then say the prompt is being sent and refuse a further prompt as already queued. The request SHALL be refused, saying why, with no waiting prompt or while the agent isn't ready.

#### Scenario: Nothing waits
- **WHEN** a client asks to send now and the slot is empty or holds a held prompt
- **THEN** it gets an error saying nothing is queued, and the agent receives nothing

#### Scenario: The turn ended meanwhile
- **WHEN** the turn ends normally as the request travels, and the waiting prompt was sent
- **THEN** the request is refused, and the agent receives the prompt once

### Requirement: Sent into the running turn
The server SHALL steer with `_session/steering`, holding the prompt's content blocks and `idleBehavior` `promptRequired`. On the outcome `injected` it SHALL add the prompt to the log as a user message and empty the slot. On `promptRequired` it SHALL send the prompt as a new turn when nothing runs, else let it wait again. On an error, the prompt SHALL wait again, or be held when no turn runs, and the log SHALL say why. Once a client has cancelled the turn, a prompt the agent then says it didn't take SHALL be held as cancelled, not sent, whether or not that turn has ended.

#### Scenario: Injected
- **WHEN** Claude's turn runs, `next` waits with an attached image, the client asks to send it now, and the agent answers `injected`
- **THEN** the agent received `next` and the image in one `_session/steering`, the log holds the user message `next` with the image, the slot is empty, and the turn is still working

#### Scenario: A permission request is open
- **WHEN** the turn waits on a permission request and the waiting prompt is steered
- **THEN** the request stays pending and can still be answered

#### Scenario: No turn to join
- **WHEN** the agent answers `promptRequired` and the turn has ended
- **THEN** the agent receives the prompt once as `session/prompt`, and the log holds one user message for it

#### Scenario: Refused
- **WHEN** the agent answers the steer with the error `The current model does not support image input` while the turn runs
- **THEN** the prompt waits again, and the log holds a notice with those words

#### Scenario: The turn is stopped meanwhile
- **WHEN** a client cancels the turn while a steer is unanswered, and the agent then answers `injected`
- **THEN** the log holds the user message once, and the slot is empty

#### Scenario: Stopped, and not taken
- **WHEN** a client cancels the turn while a steer is unanswered, the turn ends, and the agent then answers `promptRequired`
- **THEN** the prompt is held as cancelled, and the agent receives nothing more

### Requirement: A steered prompt the agent may have
When the server can't know whether the agent has a steered prompt, it SHALL hold the prompt with that as the reason, whether or not a turn runs, and SHALL NOT send it again on its own: after an answer it can't read, an outcome it doesn't know, the agent's end, or output lost with the answer. The log SHALL say first that the agent may have received it, then why that isn't known. While a steer is unanswered, a clear SHALL be refused.

#### Scenario: An unknown outcome
- **WHEN** the agent answers the steer with an outcome Brindle doesn't know while the turn runs, and the turn then ends normally
- **THEN** the prompt is held because the agent may have received it, the log says so, and the agent receives nothing more

#### Scenario: The agent exits mid-steer
- **WHEN** the agent exits before answering a steer, and the conversation is then continued
- **THEN** the prompt is held because the agent may have received it, the log says so and that the agent stopped, and the new agent isn't sent it

### Requirement: Sent after stopping the turn
With an agent that doesn't advertise steering, sending a waiting prompt now SHALL cancel the running turn as a client's cancel does, pending permission requests answered `cancelled`, but keep the prompt to be sent, and once that turn ends in any way with the agent ready, SHALL send it as a new turn. Discarding it before then SHALL empty the slot and leave the turn stopping.

#### Scenario: Stopped, then sent
- **WHEN** a turn runs with `next` waiting, the agent doesn't advertise steering, the client asks to send now, and the turn ends with stop reason `cancelled`
- **THEN** the agent received `session/cancel` and then `session/prompt` with `next`, and `next` was never held

#### Scenario: Already stopping
- **WHEN** the turn is already being cancelled and the client asks to send the waiting prompt now
- **THEN** the agent receives no second `session/cancel`, and receives the prompt once the turn ends

### Requirement: A prompt being sent survives a restart
A prompt being sent SHALL survive detaches, core restarts, and upgrades, the agent's later answer or the turn's end then deciding it as without the restart. The server SHALL NOT send it a second time on its own. When the agent stops, or its output was lost, a steered prompt SHALL be held as one the agent may have, and a prompt its turn is being stopped for SHALL be held with that reason. A client SHALL be able to discard a steered prompt once no turn runs, not before, and a later answer to it SHALL change nothing.

#### Scenario: A restart mid-steer
- **WHEN** the core restarts after writing the steer, and the agent then answers `injected`
- **THEN** the log holds the user message once, and the slot is empty

#### Scenario: The answer lost
- **WHEN** the core restarts after writing the steer and the agent's output meanwhile was lost
- **THEN** the prompt is held because the agent may have received it, the log says so and that the answer was lost, and the agent receives nothing more

#### Scenario: Discarded while its turn runs
- **WHEN** a client discards a steered prompt whose turn still runs
- **THEN** the request is refused, saying the message is with the agent, and the slot is unchanged

#### Scenario: The agent never answers
- **WHEN** the turn has ended, the steer is still unanswered, and the client discards it
- **THEN** the slot is empty, the log says the agent may have received it, and a new prompt is sent

## MODIFIED Requirements

### Requirement: A queue of one prompt
A prompt sent during a turn SHALL wait in the session's queue slot, and attached clients SHALL be told. Unless a client asks for it now (see "A waiting prompt can be sent now"), only when the turn ends with stop reason `end_turn` and the agent ready SHALL the server send it as the next turn. While the slot holds a prompt and a turn runs, a further prompt SHALL be refused with an error saying a prompt is already queued. A prompt over 256 KiB of UTF-8 SHALL be refused with an error saying why.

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
When the turn a prompt waits for, not being sent now, ends any other way than `end_turn` (cancelled, failed, or another stop reason), when the agent stops being ready or its start ends before it is ready, or when a restart loses the turn's end, the server SHALL keep the prompt in the slot as held, with the reason, and tell attached clients. It SHALL NOT send a held prompt on its own. A held prompt SHALL be in every replay and SHALL survive detaches, core restarts and upgrades.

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
