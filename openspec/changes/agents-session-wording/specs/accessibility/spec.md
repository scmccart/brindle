# Spec Delta

## MODIFIED Requirements

### Requirement: An agent zone's conversation is a log
An agent zone's chat SHALL be a log named `Chat` whose messages are nodes named by their author (`You` or the agent's name), each with the message's plain text, and in the order shown. A pending permission SHALL be an alert node holding its buttons.

#### Scenario: A reply arrives
- **WHEN** a screen reader is active and an agent's reply `Done.` is drawn after the person's prompt `Fix it`
- **THEN** the log holds a node named `You` with the text `Fix it` followed by a node named by the agent with the text `Done.`

#### Scenario: A permission is pending
- **WHEN** an agent asks permission to run a command
- **THEN** the chat holds an alert node naming the request, with its allow and reject buttons named by their labels
