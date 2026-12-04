## MODIFIED Requirements

### Requirement: The core says which optional requests it takes
When a client connects with client protocol 4, the core SHALL say in its answer whether it takes file searches of agent sessions, and whether it takes directory lookups. A client SHALL send a file search or a directory lookup only to a core that said it takes them, and a core speaking an older protocol SHALL say nothing of them.

#### Scenario: A core that searches
- **WHEN** a client that speaks protocols 1 to 4 connects to a core of this release
- **THEN** the core's answer says it takes file searches and directory lookups

#### Scenario: A core that doesn't
- **WHEN** a client connects to a core whose answer doesn't say it takes file searches
- **THEN** the client sends that core no file search, and its sessions work as before

#### Scenario: A core without directory lookups
- **WHEN** a client connects to a core whose answer doesn't say it takes directory lookups
- **THEN** the client sends that core no directory lookup, and its sessions work as before

#### Scenario: Protocol 3
- **WHEN** a client and a core agree on client protocol 3
- **THEN** the core's answer says nothing of file searches or directory lookups

## ADDED Requirements

### Requirement: A client can look up directories on the server's host
A client on protocol 4 SHALL be able to ask the core, outside any session, about directories on its host: for each of up to 32 paths, the absolute directory it names (`~` as the core's home) or that it names none; and for one typed path, whether it is a directory and the folders in its parent whose names start with its last part, at most 50, sorted, a symbolic link to a directory counted, names starting with `.` only when that part does, saying whether a bound stopped the listing.

#### Scenario: Checking paths
- **WHEN** a client asks about `~/src` and `/srv/gone`, with the core's home `/home/u`, `/home/u/src` a directory and `/srv/gone` missing
- **THEN** the answer gives `/home/u/src` for the first and nothing for the second

#### Scenario: Completing a path
- **WHEN** `/srv` holds the folders `app`, `api`, `.cache` and `logs` and the file `apple.txt`, and a client asks to complete `/srv/ap`
- **THEN** the answer says `/srv/ap` isn't a directory and lists `api` and `app`

#### Scenario: Hidden folders asked for
- **WHEN** a client asks to complete `/srv/.c` in that `/srv`
- **THEN** the answer lists `.cache`

#### Scenario: A link to a directory
- **WHEN** `~/src` is a symbolic link to `/data/src` and a client asks to complete `~/s`
- **THEN** the answer lists `src`

### Requirement: Directory lookups are bounded and refused plainly
A directory lookup SHALL be refused with an error saying why when it holds no path, more than 32 paths to check, a path over 4 KiB, or a relative path. A folder that can't be read SHALL be answered with its error, not an empty list. Lookups SHALL share the file searches' limit of four at once and their time bound, and a lookup in flight when the core restarts, is upgraded or loses its client SHALL be dropped with no answer.

#### Scenario: A relative path
- **WHEN** a client asks to complete `src/app`
- **THEN** the core answers with an error saying the path must be absolute or start with `~`

#### Scenario: An unreadable folder
- **WHEN** a client asks to complete `/root/x` and the core's user can't read `/root`
- **THEN** the core answers with an error naming `/root` and the reason
