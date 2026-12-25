# Spec Delta

## ADDED Requirements

### Requirement: The core says whether it makes small pictures
When a client connects with client protocol 4, the core SHALL say in its answer whether it makes small pictures of sent images. A core that runs where it can't make them SHALL NOT say so. A client SHALL ask for one only of a core that said it makes them, and a core speaking an older protocol SHALL say nothing of them.

#### Scenario: A Linux host
- **WHEN** a client that speaks protocols 1 to 4 connects to a core of this release on Linux
- **THEN** the core's answer says that it makes small pictures

#### Scenario: Windows
- **WHEN** a client connects to the core of a Windows machine
- **THEN** the core's answer doesn't say that it makes them, and thumbnails there are made by Brindle as before
