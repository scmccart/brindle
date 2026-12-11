## ADDED Requirements

### Requirement: A client clears an agent session's conversation
On protocol 4, the client that has an agent session attached SHALL be able to ask the server to clear its conversation when the server's welcome says it can. The server SHALL send `session/new` to the running agent in the conversation's directory, set the old session's option values on the new session, and then take the new session as the agent session's conversation, without starting the agent again.

#### Scenario: Cleared
- **WHEN** a client clears the conversation of a ready fake ACP agent after one exchange
- **THEN** the same agent process receives a second `session/new` with the conversation's directory, and the client receives the new conversation, whose id is the new session's

#### Scenario: Options set again
- **WHEN** the old session's mode is `plan`, and a client clears the conversation
- **THEN** the agent receives the set of mode `plan` on the new session before the client sees it ready

#### Scenario: A prompt during the clear
- **WHEN** a client sends a prompt after asking for a clear and before the new session is ready
- **THEN** the agent receives the prompt in the new session

### Requirement: A cleared conversation is cut from the log
When the new session is ready, the server SHALL cut every entry, plan, queued and held prompt and the usage of the old conversation from the log with one cleared event, followed by the new conversation, so a later attach or page shows only the new conversation. Kept attachment text only the cut entries named SHALL be removed as trimmed entries' is.

#### Scenario: Reattached
- **WHEN** a conversation was cleared and a client attaches
- **THEN** the replay holds only the new conversation's entries

#### Scenario: Nothing cut before the new session
- **WHEN** a clear's `session/new` is sent and not yet answered
- **THEN** the log still holds the old conversation

### Requirement: The old session is closed when the agent can
After a clear, the server SHALL send `session/close` for the old ACP session when the agent advertised `sessionCapabilities.close`, and otherwise leave it. An error answer SHALL change nothing.

#### Scenario: Advertised
- **WHEN** the agent advertised `sessionCapabilities.close` and a clear's new session is ready
- **THEN** the agent receives `session/close` with the old session's id

#### Scenario: Not advertised
- **WHEN** the agent didn't advertise it
- **THEN** the agent receives no `session/close`

### Requirement: An agent that refuses a second session is restarted for a clear
When the agent answers a clear's `session/new` with an error other than a login demand, the server SHALL add a notice that the agent couldn't start a second conversation, with its message, and that it was restarted; end the agent; and start it again with the same command, environment, host and directory, in a new conversation with the old session's option values, which then replaces the old one in the log as a clear does.

#### Scenario: Restarted
- **WHEN** a fake ACP agent answers a clear's `session/new` with an error
- **THEN** the log gets the notice with the agent's message, a new agent process receives `initialize`, `session/new` in the same directory and the carried mode, and the client then receives the cleared event and the new conversation

#### Scenario: The old conversation stays listable
- **WHEN** a clear restarted the agent, and a client lists the agent's conversations
- **THEN** the old conversation is listed

### Requirement: A failed restart for a clear keeps the old conversation
When the agent started again for a clear fails to start or to give a new session, the server SHALL leave the log holding the old conversation, end the session as a failed start does, and keep the old conversation continuable.

#### Scenario: The restart fails
- **WHEN** the agent started again for a clear refuses `initialize`
- **THEN** the log still holds the old conversation, the session is in the failed state with the start's notice, and a client's restart continues the old conversation

### Requirement: A clear during a turn cancels it first
A clear asked for while a turn runs or a permission request waits SHALL cancel the turn as a client's cancel does, and send `session/new` once the agent has answered the prompt.

#### Scenario: Waiting for permission
- **WHEN** a turn waits on a permission request and a client clears the conversation
- **THEN** the agent receives `session/cancel` and the `cancelled` outcome, and the second `session/new` only after the turn ends

### Requirement: A clear that can't be made is refused
The server SHALL refuse a clear with an error naming the reason, sending nothing to the agent, when the agent's session isn't ready (a running turn doesn't count against it), a clear is already under way, or the client isn't the one attached. Below protocol 4 the request SHALL be refused by name.

#### Scenario: Twice
- **WHEN** a client asks for a clear and asks again before the new session is ready
- **THEN** the second gets an error saying a clear is under way, and the agent received one `session/new`

#### Scenario: Stopped
- **WHEN** a client asks to clear the conversation of an agent that exited
- **THEN** it gets an error saying the agent isn't ready

### Requirement: A clear survives core restarts
A clear under way SHALL be kept in the checkpoint. A core that restarts before the new session is ready SHALL keep the old conversation in the log and add a notice that the clear didn't finish; one that restarts after SHALL show the new conversation.

#### Scenario: Killed mid-clear
- **WHEN** the core is killed after sending a clear's `session/new` and before its answer
- **THEN** after adoption the client sees the old conversation and a notice that the clear didn't finish, and can clear again

### Requirement: The cleared event's form
The cleared event SHALL be a protocol 4 transcript event carrying the last entry cut, which a protocol 4 client SHALL fold by dropping every entry up to it, and the server's welcome SHALL say whether it takes a clear.

#### Scenario: Pinned
- **WHEN** a protocol 4 client decodes the cleared event and a welcome with and without the clear flag
- **THEN** each decodes as its transcript fixture says, and a welcome without the flag encodes as before
