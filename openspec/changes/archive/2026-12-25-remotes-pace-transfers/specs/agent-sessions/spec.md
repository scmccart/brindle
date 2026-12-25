# Spec Delta

## ADDED Requirements

### Requirement: The server says how much of an upload has arrived
When a client asks for it at an upload's start, the server SHALL answer each piece of that upload with how many of its bytes have arrived so far, in the order the pieces came, whether or not the upload has failed, or the client has let go of the session, meanwhile. Without that, it SHALL answer no piece.

#### Scenario: Asked for
- **WHEN** a client starts an upload of 100 KiB, asking for acknowledgements, and sends it in pieces of 40, 40, and 20 KiB
- **THEN** the server answers with 40, 80, and 100 KiB, and then answers the end

#### Scenario: Not asked for
- **WHEN** a client starts an upload without asking, and sends three pieces
- **THEN** the server answers only the start and the end

#### Scenario: A piece past the stated length
- **WHEN** a client asked for acknowledgements and sends more bytes than it stated
- **THEN** the piece is answered, and the end gets the error that says why the upload failed

#### Scenario: A session let go
- **WHEN** a client that asked for acknowledgements detaches the session while pieces of the upload are on their way
- **THEN** each of them is answered, and nothing of the upload is kept

### Requirement: A read can say how much it wants
A client that reads a kept attachment or a sent file SHALL be able to say how many bytes it wants of it from the place it names. The server SHALL answer with at most that many, and with no more than one piece holds. Several reads of one file on their way at once SHALL be answered in the order they were asked.

#### Scenario: Part of an image
- **WHEN** a client asks for 32 KiB of a 3 MiB image from byte 65,536
- **THEN** it gets those 32 KiB, and that the whole is 3 MiB

#### Scenario: Several at once
- **WHEN** a client asks for the four quarters of a 128 KiB file without waiting between them
- **THEN** the four answers come in that order, and together are the file

#### Scenario: Past the end
- **WHEN** a client asks for 32 KiB of a file from 1 KiB before its end
- **THEN** it gets that 1 KiB
