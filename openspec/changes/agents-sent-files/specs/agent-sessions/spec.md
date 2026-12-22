# Spec Delta

## ADDED Requirements

### Requirement: Files an agent sends to the user are entries
When Claude's `SendUserFile` tool call completes, the server SHALL add an entry for its files to the conversation the call belongs to, after the call. A call that fails SHALL add no such entry, and the tool call SHALL stay in the log as any other. The server SHALL NOT answer, change, or delay the call.

#### Scenario: Two images and a report
- **WHEN** Claude's `SendUserFile` call for `/p/a.png`, `/p/b.png`, and `/p/report.pdf` with the caption `Before and after` completes
- **THEN** the conversation gets one entry with that caption, two images with their dimensions, and the file `report.pdf` with its size

#### Scenario: A failed call
- **WHEN** a `SendUserFile` call ends as failed
- **THEN** no entry for its files is added

#### Scenario: Sent by a subagent
- **WHEN** a subagent's `SendUserFile` call completes
- **THEN** the entry is in that subagent's conversation

#### Scenario: Another tool with files in its input
- **WHEN** an MCP tool named `SendUserFile`, which the agent reports as `mcp__other__SendUserFile`, completes
- **THEN** no entry for its files is added

### Requirement: What a sent-files entry holds
The entry SHALL hold the caption and, for each file in the order given, its name, its path as the agent gave it, and either the server's copy of it or why there is none. An image SHALL have its type and dimensions. Each file found SHALL have its size, and its real path and modification time when it was sent. The entry SHALL name the session's folder of copies, and SHALL NOT name the tool that sent the files, and no file's bytes SHALL be in the log or a checkpoint.

#### Scenario: One file is missing
- **WHEN** a completed call names `/p/a.png`, which exists, and `/p/gone.png`, which doesn't
- **THEN** the entry holds the image `a.png`, and `gone.png` as missing

#### Scenario: Replayed
- **WHEN** a client attaches a session with such an entry
- **THEN** the replay holds the entry as it was

### Requirement: A sent file is kept as it was sent
The server SHALL copy each sent file on the agent's host when it is sent, and SHALL serve that copy whatever happens to the original afterwards. Copies SHALL be kept in a directory private to the user, named by the server and never by the file, apart from the attachments a prompt carries, and SHALL be kept, removed after the session's keep time, and swept as attached text is. The directory SHALL NOT be named to the agent. A copy SHALL be removed when its entry is dropped from the log or cleared.

#### Scenario: The original changes
- **WHEN** an agent sends `/p/chart.png` and then overwrites it
- **THEN** a client reading the sent file gets the bytes that were sent

#### Scenario: The agent isn't given the copies
- **WHEN** a session whose agent takes additional directories has sent files
- **THEN** no request to the agent names the directory that holds them

#### Scenario: A hostile name
- **WHEN** an agent sends a file named `..\..\evil.png`
- **THEN** its copy is named by the server inside the session's directory, and nothing is written elsewhere

#### Scenario: Across a core restart
- **WHEN** a file was sent, and the core restarts
- **THEN** a client attaching afterwards can read the file

#### Scenario: A core restart while copying
- **WHEN** the core restarts after a call completed and before its files were copied
- **THEN** the conversation gets the entry once, with the files copied as they are then

#### Scenario: A conversation the server had no log of
- **WHEN** a conversation is continued by loading, its replay holds an old `SendUserFile` call, and one of its two files is still there
- **THEN** the entry holds that file as it is now, and the other as missing

### Requirement: Which files are copied
The server SHALL copy only regular files, following a link to the file it leads to, and SHALL resolve `~` as the agent's home and a relative path against the conversation's directory. It SHALL NOT open a network path or a device path, and SHALL NOT wait on a pipe. The entry SHALL give the reason a file has no copy.

#### Scenario: A pipe
- **WHEN** an agent sends the path of a FIFO
- **THEN** the entry says it isn't a file, and the session carries on without waiting

#### Scenario: A network path on Windows
- **WHEN** an agent on Windows sends `\\host\share\a.png`
- **THEN** no connection to `host` is made, and the entry says a network path isn't copied

### Requirement: Which sent files are images
The server SHALL decide whether a sent file is an image from its bytes: PNG, JPEG, GIF, and WebP of at most 50 megapixels are images. Every other file SHALL be a file whose contents the server reads only to copy it.

#### Scenario: A script named as an image
- **WHEN** an agent sends `photo.png`, whose bytes are a shell script
- **THEN** the entry holds it as a file, not an image

#### Scenario: An enormous picture
- **WHEN** an agent sends a 200 KiB PNG whose header says 60,000 by 60,000 pixels
- **THEN** the entry holds it as a file, not an image

#### Scenario: An SVG
- **WHEN** an agent sends `diagram.svg`
- **THEN** the entry holds it as a file, not an image

### Requirement: Sent files are bounded
The server SHALL keep at most 20 files of one send, files of at most 50 MiB each, and 256 MiB of sent files for a session. A file over its limit SHALL be in the entry with its size and no copy. When a send needs room, the server SHALL remove the copies of the session's oldest sends first. Sent files SHALL NOT count against what the session's attachments may hold.

#### Scenario: Too large
- **WHEN** an agent sends a 2 GiB file
- **THEN** the entry names it with its size, saying it is too large to keep, and nothing of it is copied

#### Scenario: Making room
- **WHEN** a session keeps 250 MiB of sent files and the agent sends a 20 MiB file
- **THEN** the new file is kept, and the oldest send's copies are gone

#### Scenario: Attachments keep their room
- **WHEN** a session keeps 256 MiB of sent files and the user attaches a 1 MiB image
- **THEN** the attachment is accepted

#### Scenario: Many files
- **WHEN** an agent sends 25 files at once
- **THEN** the entry holds the first 20 and says that 5 were left out

### Requirement: A client can read a sent file
A client attached to an agent session SHALL be able to read a sent file's copy by its id, a piece at a time, as it reads an attachment. A read of a copy that is no longer kept SHALL be refused with an error saying so.

#### Scenario: From a remote
- **WHEN** an agent on a remote sends a 3 MiB image and Brindle reads it over that remote's connection
- **THEN** the pieces together are the bytes that were sent

#### Scenario: No longer kept
- **WHEN** a client reads a sent file whose copy was removed to make room
- **THEN** it gets an error saying the file is no longer kept
