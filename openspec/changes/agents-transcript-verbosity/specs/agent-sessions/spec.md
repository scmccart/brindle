## ADDED Requirements

### Requirement: A notice's weight
Every notice the terminal server adds to a session's log SHALL carry a weight: `detail` for its own bookkeeping (the count of commands or options kept, a permission's options left out or of an unknown kind, a tool call's unreadable content items), else `normal`. A notice SHALL be kept in the log and its checkpoint whatever its weight. A notice that gives no weight SHALL read as `normal`.

#### Scenario: Commands bounded
- **WHEN** the agent offers 112 commands and the server keeps 100
- **THEN** the log gets the notice `the agent offered 112 commands; 100 are kept` with weight `detail`

#### Scenario: A lost line stays normal
- **WHEN** a line from the agent over the size limit is dropped
- **THEN** its notice has weight `normal`

#### Scenario: An older log
- **WHEN** Brindle reads a notice written by a core that gives no weight
- **THEN** it reads the notice as `normal`
