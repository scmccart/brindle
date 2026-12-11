# Spec Delta

## ADDED Requirements

### Requirement: An agent's directory is written one way
The server SHALL give an agent its working directory written in one form for the server's host, whatever form the client sent: in `session/new`, `session/load`, `session/resume` and `session/list`. On Windows that form SHALL use `\`, an upper-case drive letter, `.` and `..` resolved, and no trailing separator but a drive root's. On Linux it SHALL drop `.` parts and repeated or trailing separators, keep `..`, and keep case.

#### Scenario: Forward slashes on Windows
- **WHEN** a client starts an agent session on a Windows host in `c:/tmp/air7/proj/`
- **THEN** the agent receives `session/new` with `cwd` `C:\tmp\air7\proj`

#### Scenario: Dots resolved on Windows
- **WHEN** a client starts an agent session on a Windows host in `C:\src\api\..\web\.`
- **THEN** the agent receives `session/new` with `cwd` `C:\src\web`

#### Scenario: A Linux directory
- **WHEN** a client starts an agent session on a Linux host in `/home/u//src/./api/`
- **THEN** the agent receives `session/new` with `cwd` `/home/u/src/api`

#### Scenario: A link's parent kept on Linux
- **WHEN** a client starts an agent session on a Linux host in `/home/u/link/..`, and that is a directory
- **THEN** the agent receives `session/new` with `cwd` `/home/u/link/..`

#### Scenario: A continued conversation
- **WHEN** a client of an older build continues, on a Windows host, a conversation whose directory it sends as `C:/tmp/proj`
- **THEN** the agent receives `session/load` or `session/resume` with `cwd` `C:\tmp\proj`

#### Scenario: A list
- **WHEN** a client asks that session's agent for its conversations
- **THEN** the agent receives `session/list` with `cwd` `C:\tmp\proj`

### Requirement: A listing's directories match however the agent writes them
A conversation an agent lists SHALL be kept when its directory is the session's in the host's form, however the agent wrote it. On Windows, `/` and `\`, case, a trailing separator and the `/C:/…` form SHALL NOT matter. On Linux, case and `..` SHALL matter. A UNC path and a drive letter SHALL NOT match, even when they name one place.

#### Scenario: Another spelling on Windows
- **WHEN** a session on a Windows host works in `C:\tmp\proj`, and the agent lists conversations under `c:\TMP\proj\`, `C:/tmp/proj` and `/C:/tmp/proj`
- **THEN** the client receives all three

#### Scenario: Case on Linux
- **WHEN** a session on a Linux host works in `/home/u/src`, and the agent lists a conversation under `/home/u/SRC`
- **THEN** the client's reply leaves it out

#### Scenario: A share and a drive
- **WHEN** a session on a Windows host works in `Z:\proj`, and the agent lists a conversation under `\\server\share\proj`
- **THEN** the client's reply leaves it out

#### Scenario: A conversation from before
- **WHEN** a conversation was started in `C:/tmp/proj` by an earlier build, and a session on the same Windows host lists in `C:\tmp\proj`
- **THEN** the client receives that conversation
