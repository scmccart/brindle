## ADDED Requirements

### Requirement: The core says which optional requests it takes
When a client connects with client protocol 4, the core SHALL say in its answer whether it takes file searches of agent sessions. A client SHALL send a file search only to a core that said it takes them, and a core speaking an older protocol SHALL say nothing of them.

#### Scenario: A core that searches
- **WHEN** a client that speaks protocols 1 to 4 connects to a core of this release
- **THEN** the core's answer says it takes file searches

#### Scenario: A core that doesn't
- **WHEN** a client connects to a core whose answer doesn't say it takes file searches
- **THEN** the client sends that core no file search, and its sessions work as before

#### Scenario: Protocol 3
- **WHEN** a client and a core agree on client protocol 3
- **THEN** the core's answer says nothing of file searches
