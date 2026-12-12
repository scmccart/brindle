# Spec Delta

## ADDED Requirements

### Requirement: An agent zone's directory is written one way
An agent zone's directory SHALL be kept and shown in its host's one form, whether it came from `-d`, a profile's `cwd`, the directory palette, a terminal's directory or a continued conversation: on Windows with `\`, an upper-case drive letter, `.` and `..` resolved, and no trailing separator but a drive root's; on a Linux host with no `.` parts and no repeated or trailing separator. The home directory SHALL still be shown as `~`.

#### Scenario: Forward slashes on Windows
- **WHEN** the user runs `brindle agent Claude -d c:/tmp/air7/proj/` on Windows
- **THEN** the zone's breadcrumb reads `C:\tmp\air7\proj`, and so does its tooltip

#### Scenario: Under the home directory
- **WHEN** the home directory is `C:\Users\u` and the user runs `brindle agent Claude -d c:/users/u/src`
- **THEN** the breadcrumb reads `~/src`

#### Scenario: A Linux host
- **WHEN** the user opens `A8 Claude` with the profile's `cwd` set to `/srv/app/./api/`
- **THEN** the breadcrumb reads `A8:/srv/app/api`

### Requirement: A list finds its directory however it was written
A list of an agent profile's conversations SHALL be for the directory in its host's one form, and SHALL be answered by a ready zone of that profile whose directory is the same one, however either was written. The palette SHALL name the directory in that form.

#### Scenario: The run that missed
- **WHEN** on Windows the user runs `brindle agent Claude -d C:/tmp/air7/proj`, and Claude lists that directory's conversations under `C:\tmp\air7\proj`
- **THEN** the conversations palette lists them, and no message says there is no earlier conversation

#### Scenario: A zone in another spelling answers
- **WHEN** a ready `Claude` zone works in `C:\src\api`, and the user lists `Claude`'s conversations from a shell whose directory is reported as `c:\src\api\`
- **THEN** the list comes from that zone's agent, and no other agent is started

#### Scenario: Nothing earlier
- **WHEN** the user lists from a zone started with `-d C:/tmp/new`, and the agent has no conversation there
- **THEN** the palette says there is no earlier conversation in `C:\tmp\new`

### Requirement: A recent directory is listed once however it was written
A directory SHALL be recorded as recent in its host's one form, and two recorded directories that are one in the host's form SHALL be listed once. A recent directories file written by an earlier build SHALL be read without loss, each directory in that form.

#### Scenario: Two spellings recorded
- **WHEN** on Windows the user opens agents in `C:/src/api` and then in `c:\src\api\`
- **THEN** the palette's recent rows hold `C:\src\api` once

#### Scenario: A file from before
- **WHEN** Brindle on Windows reads a recent directories file that lists `C:/src/web` and `c:\SRC\web`
- **THEN** the palette lists one recent row for it, `C:\src\web` (the first of the two, in that form), and nothing else from the file is lost
