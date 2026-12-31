## MODIFIED Requirements

### Requirement: The rule's name starts as what the request is about
The editor SHALL open with the name filled in as the request's command, else the path of the file it names, written as the request's row writes it, on one line, and cut to 80 characters. It SHALL NOT take the request's title. With neither, the name SHALL be empty. The filled-in name SHALL be there only while the filter is empty or a chosen suggestion, and a name that the user typed or emptied SHALL stay.

#### Scenario: A command
- **WHEN** the editor opens on a request to run `cargo test`
- **THEN** its name is `cargo test`, which the user can change or empty

#### Scenario: Neither a command nor a file
- **WHEN** the editor opens on a request that names no command and no file
- **THEN** its name is empty

#### Scenario: A suggestion chosen
- **WHEN** the editor opens on a request to run `cargo test`, and the user chooses a suggestion
- **THEN** its name is still `cargo test`

#### Scenario: A filter written by hand
- **WHEN** the editor opens on a request to run `cargo test`, and the user types `.kind == "execute"` as the filter and saves it
- **THEN** the name is empty, and a call that the rule allows later is said to be allowed by the rule's number

#### Scenario: A typed name
- **WHEN** the user types the name `mine` and then changes the filter by hand
- **THEN** the name is still `mine`
