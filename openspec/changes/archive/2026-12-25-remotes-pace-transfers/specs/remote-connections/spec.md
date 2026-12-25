# Spec Delta

## ADDED Requirements

### Requirement: File transfers leave room for typing
On a remote's connection, Brindle SHALL limit how many bytes of files are on their way at once, in each direction, so that they wait in the connection for about a twentieth of a second, and a key press or its echo waits behind them for about a tenth of a second at most. Brindle SHALL find that limit from how long the transfer's own pieces take to arrive. However slow the connection is, one small piece SHALL be allowed on its way.

#### Scenario: Typing during an upload
- **WHEN** the user sends a prompt with a 5 MiB image over a 10 Mbit/s connection, and types in a terminal on the same remote while it is sent
- **THEN** a typed character shows about as fast as without the upload, at most about a tenth of a second later, during the whole upload

#### Scenario: Typing during a download
- **WHEN** the user shows a remote's 40 MiB sent file in its folder over a 10 Mbit/s connection, and types in a terminal on the same remote while it is downloaded
- **THEN** a typed character shows at most about a tenth of a second later than without the download

#### Scenario: A very slow connection
- **WHEN** a file is sent over a 250 kbit/s connection
- **THEN** it arrives whole, with one small piece at a time on its way

### Requirement: Paced transfers use a fast connection
The limit on the bytes on their way SHALL grow while they arrive without waiting, up to 2 MiB in each direction, and shrink when they wait. A paced transfer SHALL NOT need a setting, or a speed that the user enters.

#### Scenario: A fast connection
- **WHEN** a 40 MiB file is downloaded over a 100 Mbit/s connection with a 40 ms round trip
- **THEN** it takes no longer than it did when a single piece of 1 MiB was asked for at a time

#### Scenario: The connection slows down
- **WHEN** a connection goes from 50 Mbit/s to 5 Mbit/s during a download
- **THEN** within a few seconds a typed character again waits at most about a tenth of a second behind the download

### Requirement: Transfers of one connection share its limit
All of a connection's downloads together SHALL stay within one limit, whatever the number of zones that read, and all of its uploads within another. The image that is open SHALL be read first, then files downloaded to be shown in their folder, then thumbnails. Zones that read for the same purpose SHALL take turns, a piece each.

#### Scenario: Three zones
- **WHEN** three agent zones on `A8` each show new images, over a 10 Mbit/s connection, and the user types in a terminal on `A8`
- **THEN** a typed character waits no longer than while one zone reads

#### Scenario: Opened while thumbnails load
- **WHEN** one zone's thumbnails are being read, and the user opens an image in another zone on the same remote
- **THEN** the opened image is read before any more of the thumbnails

### Requirement: A stopped transfer leaves the connection at once
When a transfer is stopped, or what it reads isn't wanted any more, Brindle SHALL send or ask for nothing more of it. What was already on its way SHALL still count against the limit until it arrives.

#### Scenario: Stopped upload
- **WHEN** the user stops a prompt while its 5 MiB image is half sent over a 2 Mbit/s connection
- **THEN** the server has been told within about a tenth of a second beside the connection's own delay, and no more of the image follows

#### Scenario: Scrolled past
- **WHEN** a thumbnail is being read and the user scrolls far past it
- **THEN** no more of it is asked for

### Requirement: Transfers on a stalled connection
While nothing arrives, Brindle SHALL send and ask for no more than the limit, however long that lasts. A connection that comes back SHALL start again from a small limit, and what happens to a transfer whose connection was lost SHALL stay as it was: an upload and a download fail and can be tried again, and the prompt keeps its text and attachments.

#### Scenario: A network that stops for ten seconds
- **WHEN** the network to `A8` carries nothing for ten seconds during an upload, and then goes on
- **THEN** the upload goes on from where it was, and a key typed in between shows about as soon as the network is back

#### Scenario: Lost during an upload
- **WHEN** the connection to `A8` is lost during an upload and Brindle reconnects
- **THEN** the zone says the prompt wasn't sent, as before, its text and image are still in the prompt input, and sending it again works

#### Scenario: Lost while an attachment is opened
- **WHEN** the user opened their own 5 MiB image in the conversation, and the connection to `A8` is lost when half of it has arrived
- **THEN** the image loads on from there once Brindle has reconnected, and shows

### Requirement: A transfer waits for its zone
When a zone takes what it reads slower than it arrives, such as a download to a slow disk, Brindle SHALL ask for no more of that read while more than 4 MiB waits for the zone, until less than 1 MiB does. Other zones' transfers SHALL go on meanwhile. A session's transfers SHALL end with it, so that none keeps its connection open.

#### Scenario: A slow disk
- **WHEN** a 40 MiB file is downloaded over a fast connection to a disk that is much slower
- **THEN** no more than a few MiB of it wait in memory, and the download ends whole

#### Scenario: The session ends while its zone is behind
- **WHEN** an agent's session ends while a piece of its download is being written, and the user then closes its zone, the last on that remote
- **THEN** the zone was told that the download failed, and the connection to the remote ends as any unused one does

### Requirement: Transfers with the local terminal server aren't paced
Brindle SHALL NOT limit or measure transfers with the terminal server of the machine it runs on. A remote whose server doesn't take paced transfers SHALL be sent and asked for files as before.

#### Scenario: A local agent
- **WHEN** the user sends a prompt with a 5 MiB image to an agent on their own machine
- **THEN** its pieces go one after another as fast as they are written, and the server acknowledges none of them

#### Scenario: A server that doesn't
- **WHEN** Brindle connects to a remote whose server doesn't say that it takes paced transfers
- **THEN** uploads, downloads, and thumbnails work there as before
