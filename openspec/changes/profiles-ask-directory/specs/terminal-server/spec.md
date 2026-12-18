# Spec Delta

## ADDED Requirements

### Requirement: A terminal start can require its directory
A client on protocol 4 SHALL be able to mark a terminal start's directory as required. The core SHALL then start the program only when that directory, with `~` as the user's home, is an absolute directory on its host, and SHALL otherwise refuse the start with an error naming the directory, starting nothing. A start that doesn't require its directory SHALL behave as before.

#### Scenario: Present
- **WHEN** a client starts a terminal with `/srv/app` required and `/srv/app` is a directory
- **THEN** the program starts in `/srv/app`

#### Scenario: Gone
- **WHEN** a client starts a terminal with `/srv/app` required and `/srv/app` doesn't exist
- **THEN** the core answers with an error saying `/srv/app` isn't a directory there, and no session is started

#### Scenario: Not required
- **WHEN** a client starts a terminal in `/srv/app` without requiring it and `/srv/app` doesn't exist
- **THEN** the program starts in the user's home directory

#### Scenario: An older core
- **WHEN** a client requires `/srv/app`, which doesn't exist, from a core that predates required directories
- **THEN** the program starts in the user's home directory, as before
