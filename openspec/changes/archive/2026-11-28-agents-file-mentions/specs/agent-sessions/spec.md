## ADDED Requirements

### Requirement: A client can search an agent session's files
A client attached to an agent session SHALL be able to ask for the files under the session's working directory whose paths match a query, and SHALL receive at most 50 paths, relative to that directory with `/` between names, best matches first, saying whether the search stopped at a bound before it saw the whole tree. The session's agent may be in any state.

#### Scenario: A search
- **WHEN** a client attached to an agent session whose directory holds `src/main.rs` and `README.md` asks for files matching `main`
- **THEN** it receives `src/main.rs`, and not `README.md`

#### Scenario: Every file for an empty query
- **WHEN** the client asks with an empty query
- **THEN** it receives the directory's files, the shortest paths first

#### Scenario: A stopped agent
- **WHEN** the session's agent has exited and the client asks for files matching `main`
- **THEN** it receives `src/main.rs`

### Requirement: A file search stays inside the session's directory
A file search SHALL read only the session's working directory and the directories below it, at most 16 levels deep, SHALL never follow a symbolic link, and SHALL be refused for a terminal session and to a client that hasn't attached the session. It SHALL be a client's request only: the agent SHALL still be unable to make the server read a file or a directory.

#### Scenario: A link out of the tree
- **WHEN** the session's directory holds a link `outside` to a directory elsewhere that holds `main.rs`, and a client searches for `main`
- **THEN** nothing under `outside` is listed

#### Scenario: Not attached
- **WHEN** a client that hasn't attached an agent session asks to search its files
- **THEN** it gets an error saying the session isn't attached to it

#### Scenario: A terminal session
- **WHEN** a client asks to search the files of a terminal session it has attached
- **THEN** it gets an error saying it is not an agent session

#### Scenario: The agent asks
- **WHEN** the agent sends `fs/read_text_file` after a client's search
- **THEN** it receives error `-32601`

### Requirement: File searches are bounded
A file search SHALL stop after 250 ms of walking or 50,000 directory entries, and answer with what it found, marked as stopped early. A query longer than 256 bytes SHALL be refused. At most 4 searches SHALL run at once in a server; one more SHALL be refused with an error saying so. A search SHALL NOT delay the server's other sessions.

#### Scenario: A large tree
- **WHEN** a session's directory holds more than 50,000 entries and a client searches it
- **THEN** it receives the matches the search found within its bounds, marked as stopped early

#### Scenario: Too many at once
- **WHEN** four searches are running and a client asks for a fifth
- **THEN** the fifth is refused with an error saying too many file searches are running

#### Scenario: Other sessions keep going
- **WHEN** a search walks a slow directory while another session's program prints output
- **THEN** that output reaches its client while the search runs

### Requirement: A search the server can't do is refused
A search of a working directory that can't be read SHALL be refused with an error naming the directory and why. A search in flight when the core restarts, is upgraded or loses its client SHALL be dropped with no answer, and nothing of it SHALL be kept.

#### Scenario: The directory is gone
- **WHEN** an agent session's working directory has been removed and a client searches it
- **THEN** it gets an error saying the session's directory can't be read
