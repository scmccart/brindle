## MODIFIED Requirements

### Requirement: Cancelling the agent's own turn
A cancel while the agent's own turn runs SHALL hold a waiting prompt, send `session/cancel` with no prompt out, answer each pending permission request `cancelled` and each waiting form `cancel` and record those outcomes, and make the agent's own turn stopping until the agent reports itself idle or the client cancels again. A clear while it runs SHALL cancel it so, then send `session/new` without waiting.

#### Scenario: Cancel during the agent's own turn
- **WHEN** the agent runs a turn of its own, with no prompt out, and the client cancels
- **THEN** the agent receives `session/cancel`, the agent's own turn is stopping, and it ends when the agent reports itself idle, with no stop reason

### Requirement: Prompts while the agent starts
A prompt sent while the agent starts, from its spawn until it is ready (its conversation opened, the option values set, a restart after a login included), SHALL wait in the queue slot, and attached clients SHALL be told. The server SHALL send it as the first turn as soon as the agent is ready and no turn of the agent's own runs. While it waits, a further prompt SHALL be refused with an error saying a prompt is already queued.

#### Scenario: Prompt while launching
- **WHEN** a client sends a prompt before the agent has answered `initialize`, and the agent then answers `initialize` and `session/new`
- **THEN** the client is told the prompt is waiting, the agent receives `session/prompt` only after answering `session/new`, and the client is then told the slot is empty and sees it as a user message

#### Scenario: Second prompt while the agent starts
- **WHEN** a prompt is waiting while the agent starts, and a client sends another
- **THEN** it gets an error saying a prompt is already queued, and the waiting prompt is unchanged

#### Scenario: Waiting across a restart
- **WHEN** a prompt is waiting while the agent starts, the core is killed with SIGKILL before the agent answers `session/new`, a new core adopts the session, and the agent then answers
- **THEN** the agent receives the prompt once, after its answer to `session/new`

#### Scenario: The agent works by itself before it is ready
- **WHEN** a continued agent starts a turn of its own while its option values are set back, with a prompt waiting
- **THEN** the agent receives the prompt once that turn has ended, and the agent's own turn is idle after the prompt's turn

## ADDED Requirements

### Requirement: Cancelling the agent's own turn while the agent starts
A cancel SHALL stop the agent's own turn as soon as the conversation it runs in is named, also before the agent is ready. The start SHALL go on. A cancel with no turn running while the agent starts SHALL change nothing.

#### Scenario: While option values are set back
- **WHEN** a continued agent runs a turn of its own, hasn't answered the option value set before it is ready, and the client cancels twice, two seconds apart
- **THEN** the agent receives `session/cancel` twice, and its own turn has ended while it still starts

### Requirement: The server's log tells turns and stops
For each agent session the server SHALL log when a prompt's turn and the agent's own turn start, how each ends, and each stop: whether a turn ran and whose, whether it was stopping already, and what the agent was sent. An agent started again SHALL be logged with its reason. These lines SHALL hold nothing of the conversation and none of the agent's words.

#### Scenario: A turn that never ends
- **WHEN** the agent runs a turn of its own that it never ends, and the client cancels twice, two seconds apart
- **THEN** the log has the turn's start, a stop with `session/cancel` sent, a second with it sent again, and the turn's end without the agent's word

### Requirement: The log is bounded where the agent alone decides
Past 20 lines within a minute of the agent starting and ending turns of its own by its own word, the server SHALL log one line that says so, and none for further ones until it slows down. Stops, what they led to, and prompts' turns SHALL still be logged.

#### Scenario: An agent that switches without end
- **WHEN** the agent reports itself active and idle in turn, ten times a second, for five minutes
- **THEN** the log has 20 lines of its own turns and one that says that they are left out

### Requirement: A second cancel ends the agent's own turn
While the agent's own turn has been stopping for a second or more, with its conversation open and no prompt's turn running, a cancel SHALL do what the first did, `session/cancel` included, and SHALL end that turn at once, without the agent's word. With no conversation open, as while a clear opens the next, it SHALL do nothing. A message that the turn was being stopped for SHALL then be sent. What the agent reports later SHALL count as while its own turn is idle.

#### Scenario: An agent that never goes idle
- **WHEN** the agent runs a turn of its own, takes a `session/cancel`, and reports nothing more, and two seconds later the client cancels again and then sends `next`
- **THEN** the agent has received a second `session/cancel`, the agent's own turn has ended, and the agent receives `next`

#### Scenario: A prompt sent while it stops
- **WHEN** the agent's own turn has been stopping for two seconds, the client sends `next`, and then cancels
- **THEN** the agent's own turn ends, and `next` is held because the user stopped the turn

#### Scenario: The agent asks while it stops
- **WHEN** the agent's own turn has been stopping for two seconds, the agent then asks for a permission or by a form, and the client cancels
- **THEN** the request is answered `cancelled` or `cancel`, and the agent's own turn ends, both with that one cancel

### Requirement: Cancels of one press
A cancel less than a second after the one that stopped or ended the agent's own turn SHALL be of the same press: it SHALL send nothing and change nothing, neither that turn nor the turn of a message that it was stopped for. It SHALL reach any other turn. A core restart SHALL end that second. A cancel later than that, while such a message's turn runs, SHALL cancel it, as any prompt's.

#### Scenario: A double click
- **WHEN** the agent runs a turn of its own and the client cancels twice, 200 ms apart
- **THEN** the agent receives one `session/cancel`, and its own turn is stopping until it reports itself idle

#### Scenario: A double click after sending now
- **WHEN** `mine` is sent now, which stops the agent's own turn, the agent doesn't report itself idle, and two seconds later the client cancels twice, 200 ms apart
- **THEN** the agent receives `mine`, and its turn runs on

#### Scenario: Two deliberate stops after sending now
- **WHEN** `mine` is sent now, which stops the agent's own turn, the agent doesn't report itself idle, and the client cancels two seconds later and again two seconds after that
- **THEN** the first cancel ends the agent's own turn and sends `mine`, and the second cancels the turn of `mine`

#### Scenario: Restored while it stops
- **WHEN** the agent's own turn is stopping, the core is killed with SIGKILL, a new core adopts the session, and the client cancels
- **THEN** the agent's own turn ends
