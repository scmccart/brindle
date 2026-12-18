## ADDED Requirements

### Requirement: An attachment's place in a prompt
A client SHALL be able to give a prompt's attachment a place in the prompt's text, as a byte offset. The server SHALL send the agent the text before the place, the attachment there, and the text after, each attachment at its own place, two at one place in the client's order, and the unplaced after the text. A place past the text or inside a character SHALL be refused, with nothing queued or sent.

#### Scenario: A text in the middle
- **WHEN** a client sends the prompt `look at  and fix it` with a text attachment `pasted text` placed at byte 8, to an agent that accepts embedded context
- **THEN** the agent receives a text `look at `, the embedded text `pasted text`, then a text ` and fix it`, in that order

#### Scenario: An agent without embedded context
- **WHEN** the same prompt goes to an agent that doesn't accept embedded context
- **THEN** the agent receives `look at `, a link to the file that keeps `pasted text`, then ` and fix it`

#### Scenario: Placed and unplaced
- **WHEN** a client sends `see  here` with a text attachment placed at byte 4 and a link with no place
- **THEN** the agent receives `see `, the text attachment, ` here`, then the link

#### Scenario: No places
- **WHEN** a client sends a prompt whose attachments have no place
- **THEN** the agent receives the text, then the attachments, as before

#### Scenario: A place past the text
- **WHEN** a client sends the prompt `hi` with an attachment placed at byte 9
- **THEN** the prompt is refused, saying the attachment's place isn't in the prompt's text, and nothing is queued or sent

### Requirement: A placed attachment is kept with its place
The user entry of a prompt with placed attachments, and a waiting or held prompt's slot, SHALL keep each attachment's place, as an offset into the text the entry or slot holds, in what attached clients are told, in every replay, and across detaches, core restarts and upgrades; a queued prompt SHALL be sent with its places. An attachment the server no longer keeps SHALL be left out, and the text around its place sent joined.

#### Scenario: Replayed
- **WHEN** a session whose log holds `look at  and fix it` with `pasted text` placed at byte 8 is detached and a client attaches it
- **THEN** the replay holds the user entry with `pasted text` placed at byte 8

#### Scenario: A control character before the place
- **WHEN** a client sends `a\u{1}b ` with an attachment placed at byte 4
- **THEN** the user entry holds `a\u{fffd}b ` with the attachment placed at byte 6

#### Scenario: Queued
- **WHEN** a client sends a prompt with a placed attachment during a turn, and the turn ends with `end_turn`
- **THEN** the agent receives the queued prompt with the attachment at its place

#### Scenario: Across a restart
- **WHEN** the log holds a user entry with a placed attachment and the terminal server restarts
- **THEN** the entry still holds the attachment at its place

## MODIFIED Requirements

### Requirement: Prompts carry attachments
A client SHALL be able to send, with a prompt's text, a list of attachments of three kinds: a link to a file, by its path and name, text with a name, and an image with a name. The server SHALL send them to the agent after the prompt's text, in the client's order, except one with a place in the text (requirement "An attachment's place in a prompt"), and SHALL record them in the user message's log entry, where every attached client and every replay SHALL have them.

#### Scenario: A prompt with a link and a text
- **WHEN** a client sends the prompt `why does this fail?` with a text attachment named `cargo test` and a link to `src/main.rs`
- **THEN** the agent receives the prompt's text, then the attachment `cargo test`, then the link, and the log's user entry lists both attachments in that order

#### Scenario: Replayed
- **WHEN** that session is detached and a client attaches it
- **THEN** the replay holds the user message with its two attachments

#### Scenario: A prompt without attachments
- **WHEN** a client sends a prompt with no attachments
- **THEN** the agent receives the text alone, as before

#### Scenario: A prompt with an image
- **WHEN** a client sends the prompt `what is wrong here?` with a PNG image named `screenshot.png`
- **THEN** the agent receives the prompt's text, then the image, and the log's user entry lists the image by its name, type and size, with none of its bytes
