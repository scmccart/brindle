# Spec Delta

## ADDED Requirements

### Requirement: The core says whether it takes paced transfers
When a client connects with client protocol 4, the core SHALL say in its answer whether it acknowledges the pieces of an upload and takes a length on a read. A client SHALL ask for either only of a core that said so, and a core speaking an older protocol SHALL say nothing of them.

#### Scenario: A core of this release
- **WHEN** a client that speaks protocols 1 to 4 connects to a core of this release
- **THEN** the core's answer says that it takes paced transfers

#### Scenario: Protocol 3
- **WHEN** a client and a core agree on client protocol 3
- **THEN** the core's answer says nothing of paced transfers
