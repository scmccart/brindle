# Spec Delta

## ADDED Requirements

### Requirement: A client can read a sent image small
A client attached to an agent session SHALL be able to ask for a sent image scaled to fit an edge it names, from 16 to 512 px, and read the answer in pieces as it reads the copy. The answer SHALL be a PNG of the image's first frame, never enlarged. The server SHALL make it from the copy it keeps when a client first asks, and for no image that nobody asked for. Only a copy that an entry of that session's log names SHALL be used.

#### Scenario: A photo
- **WHEN** a client asks for a sent JPEG of 4,000 by 3,000 px within 264 px
- **THEN** it gets a PNG of 264 by 198 px

#### Scenario: Sent before this release
- **WHEN** a session's server is upgraded to this release, and a client asks for a small picture of an image that was sent before
- **THEN** it gets one

#### Scenario: Not an image
- **WHEN** a client asks for a small picture of a sent text file
- **THEN** it gets an error saying that the file isn't an image

#### Scenario: No longer kept
- **WHEN** a client asks for a small picture of an image whose copy was removed to make room
- **THEN** it gets an error saying the file is no longer kept

### Requirement: Images are decoded apart from the server
The server SHALL decode an image only in a program of its own that it starts for that one image, given nothing but the image's bytes, and able to open no file, reach no network, and start no program. Whatever the image's bytes do to it SHALL cost that small picture alone: every session, and the server, SHALL carry on.

#### Scenario: A decoder that crashes
- **WHEN** an image makes its decoder crash
- **THEN** the client gets an error saying the image can't be drawn, and every session on that server runs on

#### Scenario: A decoder that is taken over
- **WHEN** an image's bytes make the decoding program try to open a file
- **THEN** the program is ended by the system, and no file was opened

#### Scenario: A decoder that lies
- **WHEN** a decoding program that read some of its image says that this host can't make small pictures
- **THEN** the client gets an error saying that image can't be drawn, the next small picture is made, and none of the program's words are in the server's log

#### Scenario: Where it can't be shut in
- **WHEN** the host's kernel doesn't let the program give up opening files
- **THEN** it reads nothing of the image, and the client is told that the server can't make a small picture

### Requirement: Making small pictures is bounded
The server SHALL make one small picture at a time, each within 10 seconds and the limits on dimensions and memory that Brindle's own decoding has. The program that makes it SHALL be the first the system ends when the host runs out of memory. Small pictures SHALL be kept in memory only, 8 MiB for all sessions together, those read the longest ago going first, and SHALL be made again when asked for again.

#### Scenario: Many at once
- **WHEN** clients ask for small pictures of 20 images at the same time
- **THEN** they are made one after another, and a terminal on that server answers a key press as fast as before

#### Scenario: One that takes too long
- **WHEN** an image isn't decoded within 10 seconds
- **THEN** its program is ended, and the client gets an error saying the image can't be drawn

#### Scenario: One that the system ends
- **WHEN** the system ends the program because the host's memory ran out
- **THEN** the client is told that the server couldn't make this small picture, and not that the image can't be drawn

#### Scenario: A decoder that takes memory without end
- **WHEN** an image makes its decoder ask for more and more memory
- **THEN** its program is ended at 512 MiB, and the client gets an error saying the image can't be drawn

#### Scenario: An image over the limits
- **WHEN** a client asks for a small picture of a lossless WebP of 700 KiB
- **THEN** it gets an error saying the image can't be drawn, as Brindle would have found

#### Scenario: Across a core restart
- **WHEN** the server's core restarts and a client asks again for a small picture it had
- **THEN** it is made again, and nothing of it was kept on disk

### Requirement: A small picture that nobody wants is given up
The server SHALL end the program that makes a small picture when no client waits for that picture any more. No such program SHALL outlive the server's core, however the core ends.

#### Scenario: No longer wanted
- **WHEN** the only client that waits for a small picture lets go of its session, or leaves, while it is being made
- **THEN** its program is ended at once, and the next picture is made

#### Scenario: The core is killed
- **WHEN** the server's core is killed while a small picture is being made
- **THEN** the program that makes it ends too
