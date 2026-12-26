# agent-sessions Specification Delta

## ADDED Requirements

### Requirement: The server declares session notices
In every agent session's `initialize`, the server SHALL declare `clientCapabilities.session.notices`, beside the capabilities it declares today.

#### Scenario: Initialize
- **WHEN** a client starts an agent session running the fake ACP agent
- **THEN** the agent receives `initialize` with `clientCapabilities.session.notices` as an empty object, and the rest of `initialize` as before


### Requirement: An agent's notices are kept as notices
The server SHALL add a `notice` session update to the log of the conversation or subagent it was sent for, as a notice of weight `normal`: at the level its severity names (information, warning, or error; information for any other), holding its title, then its description on the next line when it has one. A notice that reports the conversation's Remote Control connected SHALL instead set the session's Remote Control state and add nothing. A notice sent while a continue's replay isn't shown is no part of the replay and SHALL be added too, unless the log already has one with the same level and text: that one SHALL count among the updates that weren't shown.

#### Scenario: During a replay that isn't shown
- **WHEN** an ended session is continued with `session/load`, and before its answer the agent sends a `notice` the log doesn't have, twice
- **THEN** the log gets that notice once, and the continue's notice says 1 update wasn't shown

#### Scenario: An MCP server that didn't start
- **WHEN** the agent sends a `notice` of severity `warning` titled `MCP server "docs" failed to start` with a description
- **THEN** the log gets a warning notice holding the title and, on the next line, the description, and no agent message

#### Scenario: An unknown severity
- **WHEN** the agent sends a `notice` of severity `celebration` titled `Done`
- **THEN** the log gets an information notice `Done`

#### Scenario: A subagent's
- **WHEN** the agent sends a `notice` for a subagent's session
- **THEN** that subagent's log gets the notice, and the conversation's log doesn't

### Requirement: The server keeps Remote Control's state
The server SHALL keep whether a session's Remote Control is on, with its link when given, or off, as last reported by the agent's connection notice or by the agent's answer to its `remote-control` command, whoever sent the command. It SHALL be in every replay and SHALL survive core restarts and upgrades.

#### Scenario: Connected at start-up
- **WHEN** the agent sends a `notice` titled `Remote Control connected` whose description holds `https://claude.ai/code/session_1`
- **THEN** the session's Remote Control is on with that link, and the log gets no entry

#### Scenario: Failed at start-up
- **WHEN** the agent sends a `notice` of severity `warning` titled `Could not start Remote Control` with the description `Disabled by policy`
- **THEN** the state stays unknown, and the log gets a warning notice with both texts

#### Scenario: Typed by the user
- **WHEN** the user sends the prompt `/remote-control off` and the agent answers `Remote Control is off. Run /remote-control to reconnect.`
- **THEN** the state is off, and the conversation shows the prompt and the answer

#### Scenario: Typed, and refused
- **WHEN** Remote Control is on, the user sends the prompt `/remote-control off`, and the agent answers with a JSON-RPC error
- **THEN** the state stays on, and the conversation shows the error's words

#### Scenario: Typed, and answered unreadably
- **WHEN** Remote Control is on, the user sends the prompt `/remote-control off`, and the agent's answer isn't one the server can read
- **THEN** the state is unknown

#### Scenario: Typed, and stopped
- **WHEN** Remote Control is on, and the user sends the prompt `/remote-control off` and stops it before the agent says anything
- **THEN** the state is unknown, and the log gets a warning notice that it may be on or off

### Requirement: Remote Control's link
The link kept with Remote Control's state SHALL be the first `https` URL in the agent's report whose host is exactly `claude.ai`, with no user or port. Any other URL SHALL be left out. The link SHALL NOT be written to any log.

#### Scenario: Another site's link
- **WHEN** the agent's connection notice holds only the URL `https://example.com/session_1`
- **THEN** the state is on, without a link

#### Scenario: A host that only looks alike
- **WHEN** the agent's connection notice holds only the URL `https://claude.ai@example.com/session_1` or `https://claude.ai.example.com/session_1`
- **THEN** the state is on, without a link

### Requirement: When Remote Control's state is unknown
Remote Control's state SHALL be unknown until the agent reports it, and again once the agent's process ends or needs a login, the conversation is cleared or rewound, or a continue starts. A connection the agent reports after that SHALL be the state, whether the report comes before or after its answer to the clear, the rewind, or the continue.

#### Scenario: The conversation is cleared
- **WHEN** Remote Control is on and the user clears the conversation
- **THEN** the state is unknown until the agent reports it again

#### Scenario: Connected again during a rewind
- **WHEN** Remote Control is on, the user rewinds the conversation, and the agent reports Remote Control connected with another link, before it answers the rewind or after
- **THEN** the state is on with the other link

#### Scenario: A refused rewind
- **WHEN** Remote Control is on and the agent refuses a rewind
- **THEN** the state stays on

### Requirement: A client turns Remote Control on or off
On protocol 4, when the server's welcome says it can, a client SHALL be able to ask for Remote Control on or off. The server SHALL send the agent `/remote-control` or `/remote-control off` as a prompt, say that the state is changing until the agent answers, and add neither the command nor a recognized answer to the log. An agent message with an id SHALL be the conversation's, and never part of the answer.

#### Scenario: Turned on
- **WHEN** a client asks for Remote Control on, and the agent answers `Remote Control is active.` with the URL `https://claude.ai/code/session_1`
- **THEN** clients see it changing and then on with that link, and the log has no new entry

#### Scenario: The agent writes meanwhile
- **WHEN** a client asks for Remote Control off, and before or after `Remote Control is off.` the agent sends a message of 8 KiB with an id
- **THEN** the state is off, and the log has the whole message as an agent message

### Requirement: A Remote Control change that didn't work
When the agent answers a Remote Control change saying that it couldn't make it, or with an error and no stop before it, the server SHALL restore the earlier state. For any other answer that isn't recognized, or none, the state SHALL be unknown. An answer that says the opposite of what was asked is another change's: the state SHALL be unknown, unless this change's own answer follows it. In each case the server SHALL add the answer's text, or what went wrong, as a warning notice.

#### Scenario: Refused by policy
- **WHEN** a client asks for it on, and the agent answers `Could not start Remote Control: disabled by your organization`
- **THEN** the state is what it was before, and the log gets a warning notice with that text

#### Scenario: Refused with an error
- **WHEN** Remote Control is on, a client asks for it off, and the agent answers with the JSON-RPC error `Remote Control can't be changed while Claude is working.`
- **THEN** the state is on, and the log gets a warning notice with the error's words

#### Scenario: Words Brindle doesn't know
- **WHEN** Remote Control is on, a client asks for it off, and the agent answers `Remote Control disconnected.`
- **THEN** the state is unknown, and the log gets a warning notice with that text

### Requirement: Refusing a Remote Control change
The server SHALL refuse a Remote Control change, without asking the agent, when the agent doesn't offer a `remote-control` command that takes `off`, isn't ready, or is working, or while another change is out.

#### Scenario: While the agent works
- **WHEN** a turn runs and a client asks for Remote Control off
- **THEN** the request fails saying the agent is working, and the agent receives nothing

#### Scenario: Not offered
- **WHEN** the agent offers no `remote-control` command and a client asks for it on
- **THEN** the request fails saying the agent has no Remote Control, and the agent receives nothing

#### Scenario: A person's own command of that name
- **WHEN** the agent offers a `remote-control` command whose hint is `[device]` and a client asks for it on
- **THEN** the request fails saying the agent has no Remote Control, and the agent receives nothing

### Requirement: Prompts during a Remote Control change
While Remote Control is changing, the server SHALL keep a prompt from a client in the queue slot and send it once the agent has answered, whatever the answer. The change SHALL NOT discard a waiting or held prompt or go ahead of one that waits. It SHALL survive a core restart.

#### Scenario: A prompt meanwhile
- **WHEN** a client sends a prompt while Remote Control is changing
- **THEN** the prompt waits in the queue slot and is sent once the agent has answered

#### Scenario: Across a restart
- **WHEN** the core is killed with SIGKILL while Remote Control is changing, a new core adopts the session, and the agent then answers that it is active
- **THEN** the state is on, and the log has no new entry

### Requirement: Stopping a Remote Control change
A stop while Remote Control is changing and no turn runs SHALL send the agent `session/cancel` once and hold a waiting prompt. The agent's answer SHALL end the change; when it says nothing of the state, the state SHALL be unknown, and the log SHALL get a warning notice that it may be on or off.

#### Scenario: Stopped
- **WHEN** Remote Control is on, a client asks for it off and then stops, and the agent answers `cancelled` with no message
- **THEN** the state is unknown, and the log gets a warning notice that Remote Control may be on or off

#### Scenario: Stopped, and answered with an error
- **WHEN** Remote Control is on, a client asks for it off and then stops, and the agent answers with a JSON-RPC error
- **THEN** the state is unknown

### Requirement: A second stop ends a Remote Control change
A stop a second or more after the last, while a stopped Remote Control change isn't answered, SHALL send `session/cancel` once more and end the change as if it had been answered cancelled: with the state unknown unless the agent had said it, and the warning notice. A stop sooner than that SHALL do nothing. An answer to that change that comes later SHALL NOT set the state or be added to the log; one that contradicts the state known by then SHALL make it unknown.

#### Scenario: Never answered
- **WHEN** a client asks for Remote Control on, the agent answers nothing, and the user stops it twice, two seconds apart
- **THEN** the state is unknown, the log has a warning notice that it may be on or off, and the next prompt is sent to the agent

#### Scenario: A double press
- **WHEN** the user stops the change twice within a second
- **THEN** the agent receives `session/cancel` once, and Remote Control is still changing

#### Scenario: Answered late
- **WHEN** the agent answers `Remote Control is active.` after the second stop
- **THEN** the state stays unknown, and the log has no new entry
