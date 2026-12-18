# Spec Delta

## MODIFIED Requirements

### Requirement: Transcript event forms are fixed for each protocol version
On a connection that negotiated client protocol 4, the server SHALL send only the transcript event kinds and enumerated values of protocol 4 as first released, and those the client asked for in its greeting; once a release has shipped protocol 4, a new kind or value SHALL come with a new client protocol version, or SHALL be sent only to a client whose greeting asked for it. Within protocol 4 an event MAY gain optional fields, which a protocol 4 client SHALL be able to ignore.

#### Scenario: Every event decodes
- **WHEN** a protocol 4 client decodes every transcript event of an agent session's turn, queue, permission, cancel, login, trim and exit
- **THEN** each decodes as one of protocol 4's event forms

#### Scenario: An unknown field is ignored
- **WHEN** a protocol 4 client decodes a protocol 4 event that carries an extra field it doesn't know
- **THEN** it decodes to the same event as without the field

#### Scenario: A login demand without methods
- **WHEN** a protocol 4 client decodes the "login required" agent state with a message and no methods
- **THEN** its encoding is the same as before login methods existed

#### Scenario: A conversation without a title
- **WHEN** a protocol 4 client decodes a conversation event the agent gave no title
- **THEN** its encoding is the same as before conversation titles existed

#### Scenario: A tool call without content
- **WHEN** a protocol 4 client decodes a tool call entry with no content, locations, raw input or raw result
- **THEN** its encoding is the same as before tool call content existed

#### Scenario: Tool content decodes
- **WHEN** a protocol 4 client decodes every transcript event of a turn whose tool calls hold text, a file change and command output
- **THEN** each decodes as one of protocol 4's event forms


#### Scenario: A move sent only to a client that asked
- **WHEN** a session moves to `/srv/b` while two protocol 4 clients are attached, one whose greeting asked for moves and one whose greeting didn't
- **THEN** the first receives the moved event and the record saying how the session would be moved; the second receives neither, receives the moved notice and the record with `/srv/b`, and every event it receives decodes as one of protocol 4's first forms
