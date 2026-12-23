## MODIFIED Requirements

### Requirement: An agent zone's conversation is a log
An agent zone's conversation SHALL be a log named `Conversation` whose messages are nodes named by their author (`You` or the agent's name), each with the message's plain text, and in the order shown. A pending permission SHALL be an alert node holding its buttons and, as its text, what its row shows of what is approved: the command and its directory, the raw input, the files, or that the agent gave none of them.

#### Scenario: A reply arrives
- **WHEN** a screen reader is active and an agent's reply `Done.` is drawn after the person's prompt `Fix it`
- **THEN** the log holds a node named `You` with the text `Fix it` followed by a node named by the agent with the text `Done.`

#### Scenario: A permission is pending
- **WHEN** an agent asks permission to run a command
- **THEN** the conversation holds an alert node naming the request, with its allow and reject buttons named by their labels

#### Scenario: A command the title doesn't hold
- **WHEN** a screen reader is active and an agent asks permission titled `Run command?` to run `npm publish`
- **THEN** the alert node named `Run command?` holds the text `npm publish`
