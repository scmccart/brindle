# agent-sessions Specification Delta

## ADDED Requirements

### Requirement: The server declares session notices
In every agent session's `initialize`, the server SHALL declare `clientCapabilities.session.notices`, beside the capabilities it declares today.

#### Scenario: Initialize
- **WHEN** a client starts an agent session running the fake ACP agent
- **THEN** the agent receives `initialize` with `clientCapabilities.session.notices` as an empty object, and the rest of `initialize` as before


### Requirement: An agent's notices are kept as notices
The server SHALL add a `notice` session update to the log as a notice of weight `normal`: at the level its severity names (information, warning, or error; information for any other), holding its title, then its description on the next line when it has one. A notice that reports Remote Control connected SHALL instead set the session's Remote Control state and add nothing.

#### Scenario: An MCP server that didn't start
- **WHEN** the agent sends a `notice` of severity `warning` titled `MCP server "docs" failed to start` with a description
- **THEN** the log gets a warning notice holding the title and, on the next line, the description, and no agent message

#### Scenario: An unknown severity
- **WHEN** the agent sends a `notice` of severity `celebration` titled `Done`
- **THEN** the log gets an information notice `Done`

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

### Requirement: Remote Control's link
The link kept with Remote Control's state SHALL be the first `https` URL in the agent's report whose host is `claude.ai`. Any other URL SHALL be left out.

#### Scenario: Another site's link
- **WHEN** the agent's connection notice holds only the URL `https://example.com/session_1`
- **THEN** the state is on, without a link

### Requirement: When Remote Control's state is unknown
Remote Control's state SHALL be unknown until the agent reports it, and again once the agent's process ends, the conversation is cleared or rewound, or a continue starts.

#### Scenario: The conversation is cleared
- **WHEN** Remote Control is on and the user clears the conversation
- **THEN** the state is unknown until the agent reports it again

### Requirement: A client turns Remote Control on or off
On protocol 4, when the server's welcome says it can, a client SHALL be able to ask for Remote Control on or off. The server SHALL send the agent `/remote-control` or `/remote-control off` as a prompt, say that the state is changing until the agent answers, and add neither the command nor a recognized answer to the log.

#### Scenario: Turned on
- **WHEN** a client asks for Remote Control on, and the agent answers `Remote Control is active.` with the URL `https://claude.ai/code/session_1`
- **THEN** clients see it changing and then on with that link, and the log has no new entry

### Requirement: A Remote Control change that didn't work
When the agent's answer to a Remote Control change isn't recognized, or its turn fails, the server SHALL restore the earlier state and add the answer's text, or the failure, as a warning notice.

#### Scenario: Refused by policy
- **WHEN** a client asks for it on, and the agent answers `Could not start Remote Control: disabled by your organization`
- **THEN** the state is what it was before, and the log gets a warning notice with that text

### Requirement: Refusing a Remote Control change
The server SHALL refuse a Remote Control change, without asking the agent, when the agent doesn't offer the `remote-control` command, isn't ready, or is working.

#### Scenario: While the agent works
- **WHEN** a turn runs and a client asks for Remote Control off
- **THEN** the request fails saying the agent is working, and the agent receives nothing

#### Scenario: Not offered
- **WHEN** the agent offers no `remote-control` command and a client asks for it on
- **THEN** the request fails saying the agent has no Remote Control, and the agent receives nothing

### Requirement: A Remote Control change is a turn
While Remote Control is changing, the session SHALL take prompts as it does during a turn, and the change SHALL survive a core restart.

#### Scenario: A prompt meanwhile
- **WHEN** a client sends a prompt while Remote Control is changing
- **THEN** the prompt waits in the queue slot and is sent once the agent has answered

#### Scenario: Across a restart
- **WHEN** the core is killed with SIGKILL while Remote Control is changing, a new core adopts the session, and the agent then answers that it is active
- **THEN** the state is on, and the log has no new entry
