## ADDED Requirements

### Requirement: The core says its home directory
On a connection that negotiated protocol 4, the core SHALL say in its `WELCOME` the home directory it expands `~` with, as an absolute path in its host's form. It SHALL leave it out when it knows none, and on an older protocol. A client SHALL treat a home directory that isn't absolute on that host, is over 4 KiB, or has a control character (one that turns the text's direction included) as not said.

#### Scenario: Said
- **WHEN** a client on protocol 4 connects to a core running as a user whose home directory is `/home/u`
- **THEN** the `WELCOME` says the home directory is `/home/u`

#### Scenario: An older client
- **WHEN** a client that offers at most protocol 3 connects
- **THEN** the `WELCOME` is byte for byte what it was before

#### Scenario: An older core
- **WHEN** a client connects to a core that says no home directory
- **THEN** the connection works as before, and the client knows no home directory for that host

#### Scenario: Not a path
- **WHEN** a core's `WELCOME` says the home directory is `home/u`
- **THEN** the client connects and knows no home directory for that host

#### Scenario: A control character
- **WHEN** a core's `WELCOME` says the home directory is `/home/u` followed by a line break and an escape sequence
- **THEN** the client connects and knows no home directory for that host
