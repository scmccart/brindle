# Spec Delta

## ADDED Requirements

### Requirement: A sent file is kept as it was sent
The server SHALL copy each file of a sent-files entry on the agent's host when it is sent, and SHALL serve that copy whatever happens to the original afterwards. The entry SHALL say which files have a copy, and why another has none. Copies SHALL be kept in a directory private to the user, named by the server and never by the file, apart from the attachments a prompt carries. The directory SHALL NOT be named to the agent.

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

#### Scenario: Loaded again
- **WHEN** a conversation is loaded into a new session, and a file its agent sent is still there
- **THEN** the entry has a copy of that file as it is then

### Requirement: Sent files go with their session
The server SHALL remove a sent file's copy when its entry is dropped from the log, cleared, or cut by a rewind, and all of a session's copies when the session ends, whatever the attachments' keep time. Copies that no live session has SHALL be removed when their terminal server next sweeps their directory. A terminal server SHALL NOT remove the copies of another one's session until 14 days after the last was written.

#### Scenario: The session ends
- **WHEN** a session with sent files is closed, and the attachments' keep time is 14 days
- **THEN** the copies are gone, and the attachments of its prompts are still kept

#### Scenario: After a reboot
- **WHEN** a host was restarted while a session had sent files, and a terminal server starts there
- **THEN** the copies of that session are removed

#### Scenario: Two terminal servers and one directory
- **WHEN** two terminal servers keep their attachments in one directory, a session of the first has sent files, and the second starts
- **THEN** the first one's copies are still there

#### Scenario: Rewound
- **WHEN** a conversation is rewound to before the message in whose turn a file was sent
- **THEN** the copy of that file is gone

### Requirement: Which sent files are images
The server SHALL decide whether a sent file is an image from its bytes: PNG, JPEG, GIF, and WebP of at most 50 megapixels are images, and the entry SHALL hold their type and dimensions. Every other file SHALL be a file whose contents the server reads only to copy it.

#### Scenario: A script named as an image
- **WHEN** an agent sends `photo.png`, whose bytes are a shell script
- **THEN** the entry holds it as a file, not an image

#### Scenario: An enormous picture
- **WHEN** an agent sends a 200 KiB PNG whose header says 60,000 by 60,000 pixels
- **THEN** the entry holds it as a file, not an image

#### Scenario: An SVG
- **WHEN** an agent sends `diagram.svg`
- **THEN** the entry holds it as a file, not an image

### Requirement: Copies of sent files are bounded
The server SHALL copy files of at most 50 MiB each, and SHALL keep at most 256 MiB of copies for a session and 4 GiB for all of them. A call SHALL be answered within 30 seconds of being taken, copying included. A file over a bound SHALL be in the entry with its size and no copy. Copies SHALL NOT count against what the session's attachments may hold.

#### Scenario: Too large
- **WHEN** an agent sends a 2 GiB file
- **THEN** the entry names it with its size, saying it is too large to keep, and nothing of it is copied

#### Scenario: A file that grows while it is copied
- **WHEN** an agent sends a log of 1 MiB that another program keeps writing to
- **THEN** its copy holds at most the 1 MiB that was there when the server opened it

#### Scenario: Attachments keep their room
- **WHEN** a session keeps 256 MiB of sent files and the user attaches a 1 MiB image
- **THEN** the attachment is accepted

### Requirement: Making room for sent files
When a send needs room, the server SHALL remove the copies of the session's older sends, the oldest first, and never those of a newer one or of another session.

#### Scenario: Making room
- **WHEN** a session keeps 250 MiB of sent files and the agent sends a 20 MiB file
- **THEN** the new file is kept, and the oldest send's copies are gone

#### Scenario: A send larger than the room
- **WHEN** an agent sends ten files of 40 MiB in one call
- **THEN** the first six have copies, and the entry says there was no room for the other four

#### Scenario: Many old sends loaded again
- **WHEN** a conversation whose sends hold 1 GiB in all is loaded into a new session
- **THEN** the newest sends have copies, up to 256 MiB, and the older ones say there was no room

#### Scenario: Another session is full
- **WHEN** the sessions of a host keep 4 GiB of sent files, and an agent whose session has none sends a file
- **THEN** the entry names the file and says there was no room, and every other session's copies are still there

### Requirement: A client can read a sent file
A client attached to an agent session SHALL be able to read a sent file's copy by its id, a piece at a time, as it reads an attachment. The server SHALL serve only a copy that an entry of that session's log names. A read of a copy that is no longer kept SHALL be refused with an error saying so.

#### Scenario: From a remote
- **WHEN** an agent on a remote sends a 3 MiB image and Brindle reads it over that remote's connection
- **THEN** the pieces together are the bytes that were sent

#### Scenario: Another session's file
- **WHEN** a client attached to one session asks it for the id of a file that only another session sent
- **THEN** it gets an error, and none of the file

#### Scenario: No longer kept
- **WHEN** a client reads a sent file whose copy was removed to make room
- **THEN** it gets an error saying the file is no longer kept

### Requirement: What send_files says of pictures
The description of `send_files` SHALL say that images appear as pictures and other files as links. Its answer SHALL say of a shown image that can't be a picture that it is shown as a link, and why.

#### Scenario: An image over the limit
- **WHEN** an agent sends `map.png`, a PNG of 80 MiB
- **THEN** the answer says that `map.png` is shown as a link because it is over 50 MiB
