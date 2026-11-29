## ADDED Requirements

### Requirement: The server keeps the context window's usage
When the agent sends `usage_update` with whole numbers `used` and `size` for the conversation's ACP session, the server SHALL keep them as the conversation's usage and send the conversation with it to attached clients. An update that changes nothing the server keeps, one before the conversation is known, one for another session, and one whose `used` or `size` isn't a whole number SHALL send nothing.

#### Scenario: Usage
- **WHEN** the fake ACP agent sends `usage_update` with `used` 14201 and `size` 258400 during a turn
- **THEN** the client receives the conversation with usage 14201 of 258400

#### Scenario: The same usage again
- **WHEN** the agent then sends `usage_update` with `used` 14201 and `size` 258400 and another `_meta`
- **THEN** the client receives nothing for it

#### Scenario: Unreadable
- **WHEN** the agent sends `usage_update` with `used` `"many"`
- **THEN** the client receives nothing for it, the conversation keeps its usage, and the session goes on

### Requirement: The server keeps the session's cost
A `usage_update`'s cost, `{amount, currency}`, SHALL be kept as the conversation's cost and sent with it. An update without a cost SHALL keep it, and one whose cost is `null` SHALL clear it.

#### Scenario: Cost
- **WHEN** the agent sends `usage_update` with `cost` `{"amount": 0.25, "currency": "USD"}`
- **THEN** the conversation the client receives holds the usage and the cost 0.25 USD

#### Scenario: An update without a cost
- **WHEN** the agent then sends `usage_update` with `used` 340000, `size` 400000 and no `cost`
- **THEN** the conversation holds the new usage and still the cost 0.25 USD

### Requirement: The server keeps everything the agent says of its session
The server SHALL keep every key of a `session_info_update` and a `usage_update` with the conversation, whether ACP defines it or not: the title, usage, `updatedAt` and cost typed, every other key, `_meta` included, as sent. A key an update leaves out SHALL keep its value. Each key SHALL replace its kept value, and each key of `_meta` its own, so a `_meta` naming one namespace keeps the others. It SHALL live as the usage does.

#### Scenario: Claude's metadata over a turn
- **WHEN** the agent sends `usage_update` with `_meta` `{"_claude/model": "m", "_claude/rateLimit": {"status": "allowed"}}`, then one with `_meta` `{"_claude/model": "n"}`
- **THEN** the conversation keeps the rate limit `{"status": "allowed"}` and the model `n`

#### Scenario: Codex's thread status
- **WHEN** a titled conversation's agent sends `session_info_update` with only `_meta` `{"codex": {"threadStatus": {"type": "active", "activeFlags": ["waitingOnApproval"]}}}`, then one with `{"codex": {"threadStatus": {"type": "idle"}}}`
- **THEN** the conversation keeps its title, and its thread status is `{"type": "idle"}` with no flags

#### Scenario: When it was updated
- **WHEN** the agent sends `session_info_update` with `updatedAt` `2026-11-28T19:05:19.463Z`, then one with only a title
- **THEN** the conversation keeps the time `2026-11-28T19:05:19.463Z`

#### Scenario: A key ACP doesn't define
- **WHEN** the agent sends `session_info_update` with `"pinned": true`
- **THEN** the conversation the client receives holds `"pinned": true`

### Requirement: What the server keeps of a session is bounded
A key, or a `_meta` key, that would take what is kept of one update kind past 16 KiB encoded SHALL be left out, the kept value staying, and counted with the conversation.

#### Scenario: Too much
- **WHEN** the agent sends a `usage_update` whose `_meta` holds a 20 KiB value under one key and a small value under another
- **THEN** the conversation keeps the small value, leaves the large one out, and counts one key left out

### Requirement: A conversation keeps its usage
The conversation's usage SHALL survive a core restart and an upgrade, the agent's exit, and an agent restart that continues the same ACP session, including a load whose replayed updates aren't shown, where a replayed usage SHALL apply. A new ACP session SHALL start with no usage.

#### Scenario: Core killed after a usage
- **WHEN** the agent has sent a usage, the core is killed with SIGKILL, and a new core adopts the session
- **THEN** a client attaching afterwards receives the conversation with that usage

#### Scenario: After the agent exits
- **WHEN** an agent that offered `session/resume` sent a usage and then exited
- **THEN** a client attaching afterwards receives the conversation with that usage

#### Scenario: A new session
- **WHEN** an agent session continues a conversation the server no longer has, in a new server session
- **THEN** its conversation has no usage until the agent sends one

### Requirement: The agent's title capability is on the conversation
The conversation SHALL say whether its agent advertised `sessionCapabilities.title` in `initialize`. An object there SHALL count as advertised, and anything else as not.

#### Scenario: Advertised
- **WHEN** the agent answers `initialize` with `sessionCapabilities` `{"title": {}}` and starts a session
- **THEN** the client receives the conversation marked as taking a title

#### Scenario: Not advertised
- **WHEN** the agent answers `initialize` with `sessionCapabilities` `{"list": {}}`
- **THEN** the conversation isn't marked as taking a title

### Requirement: A client names the conversation through the server
On protocol 4, a client SHALL be able to ask the server to give a ready agent's conversation a title. The server SHALL clean the title as an agent's is cleaned, send it with `session/set_title`, and take the title in the agent's answer, else the title sent, as the conversation's. An agent's error SHALL leave the title and add a warning notice naming the title and the agent's message.

#### Scenario: Renamed
- **WHEN** a client asks for the title `Build` and the fake ACP agent answers `{"title": "Build"}`
- **THEN** the agent received `session/set_title` with the session's id and `Build`, and the client receives the conversation titled `Build`

#### Scenario: The agent stores another title
- **WHEN** the agent answers a request for `  Build  ` with `{"title": "build"}`
- **THEN** the agent received `Build`, and the conversation's title is `build`

#### Scenario: The agent refuses
- **WHEN** the agent answers `session/set_title` with an error `title too long`
- **THEN** the conversation keeps its title, and the log gets a warning notice naming the title and `title too long`

### Requirement: Naming a conversation that can't be named
The server SHALL refuse a request to name a conversation with an error naming the reason, sending nothing to the agent, when the agent isn't ready, didn't advertise the title capability, the title is blank once cleaned, or an earlier request to name it is unanswered. A title equal to the conversation's SHALL be accepted with nothing sent. Below protocol 4 the request SHALL be refused by name.

#### Scenario: Not advertised
- **WHEN** a client asks to name the conversation of an agent that didn't advertise the capability
- **THEN** it gets an error saying the agent can't take a title, and the agent receives nothing

#### Scenario: One at a time
- **WHEN** a client asks for a title, and asks for another before the agent answers
- **THEN** the second gets an error saying a rename is in progress, and the agent received only the first

#### Scenario: Stopped
- **WHEN** a client asks to name the conversation of an agent that exited
- **THEN** it gets an error saying the agent isn't ready

## MODIFIED Requirements

### Requirement: The session list shows agent sessions
On protocol 4 the session list SHALL mark each agent session with its activity (`idle`, `working`, `blocked`, `done` or `error`, the names of program status), the name the agent gave in `initialize`, its conversation's title when it has one, and the time the agent last said the conversation changed (`updatedAt`) when it said one, whatever the agent's state. `working` covers starting, logging in and a running turn, `blocked` a pending permission request, `done` a turn that ended with `end_turn`, `idle` a cancelled turn or a new session, and `error` everything that stopped the agent or a turn, a login demand included.

#### Scenario: Blocked and done
- **WHEN** one agent session waits on a permission request and another has finished a turn with `end_turn`
- **THEN** the list shows the first as `blocked` and the second as `done`

#### Scenario: Turn refused by the model
- **WHEN** an agent ends a turn with stop reason `refusal`
- **THEN** the session's activity is `error`

#### Scenario: Logging in
- **WHEN** an agent session's agent is logging in
- **THEN** the list shows it as `working`

#### Scenario: A titled conversation
- **WHEN** an agent has titled its conversation `Hello.txt file creation` and finished its turn
- **THEN** the list shows the session as `done` with the title `Hello.txt file creation`

#### Scenario: Untitled
- **WHEN** an agent session's agent has given no title
- **THEN** the list shows the session with no title

#### Scenario: When it changed
- **WHEN** an agent has sent `session_info_update` with `updatedAt` `2026-11-28T19:05:19.463Z`
- **THEN** the list carries that time for the session
