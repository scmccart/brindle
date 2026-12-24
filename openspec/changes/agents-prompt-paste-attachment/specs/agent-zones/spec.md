## ADDED Requirements

### Requirement: A large paste becomes a text attachment
Pasted text of more than 256 lines or more than 16 KiB, counted as the prompt input would hold it, or that would leave the input holding more than 256 KiB as the server counts a prompt, SHALL be attached whole as a text attachment, whatever else the clipboard holds, with its marker put at the cursor in place of the selection. The notice line SHALL say it was attached and under what name. Smaller pasted text SHALL insert as before.

#### Scenario: A long log
- **WHEN** the prompt input holds `look at ` with the cursor at its end and the user pastes 300 lines of text
- **THEN** the input holds `look at ` followed by the marker `pasted text · 300 lines`, the attachment row shows `pasted text` with its line count and size, and the notice line says the pasted text is attached as `pasted text` and that pasting again right away inserts it as text

#### Scenario: Many bytes on few lines
- **WHEN** the user pastes 20 KiB of text on one line
- **THEN** it is attached as `pasted text`, with its marker at the cursor

#### Scenario: A short paste
- **WHEN** the user pastes 200 lines holding 2 KiB of text into an empty prompt input
- **THEN** the text is inserted, and nothing is attached

#### Scenario: A paste that passes the prompt's bound
- **WHEN** the prompt input holds 250 KiB of text and the user pastes 10 lines holding 8 KiB
- **THEN** the 8 KiB are attached as `pasted text`, and the notice line says the prompt would pass the 256 KiB its text takes

#### Scenario: Line breaks counted as the input holds them
- **WHEN** the user pastes 256 lines ending in `\r\n`, 15 KiB in all
- **THEN** the text is inserted, and nothing is attached

#### Scenario: Large text and an image
- **WHEN** the clipboard holds 300 lines of text and an image, and the user pastes into an empty prompt input
- **THEN** the text is attached as `pasted text`, the image is not attached, and Paste Image then attaches the image

### Requirement: A pasted attachment's name and labels
A pasted text attachment SHALL be named `pasted text`, or `pasted text 2`, `pasted text 3` and on, taking the first number no attachment of the draft holds. Its item in the attachment row SHALL read its name, line count and size, as `pasted text · 412 lines · 21 KiB`, and its marker its name and line count, as `pasted text · 412 lines`.

#### Scenario: Two large pastes
- **WHEN** the user pastes 300 lines, types ` and `, and pastes 400 lines into an empty prompt input
- **THEN** the input holds the marker `pasted text · 300 lines`, ` and `, then the marker `pasted text 2 · 400 lines`, and the row shows both items

#### Scenario: After a removal
- **WHEN** the row holds `pasted text 2` alone, and the user pastes 300 lines
- **THEN** the new attachment is named `pasted text`

### Requirement: A pasted attachment's marker
A pasted attachment's marker SHALL be one unit of the prompt input's text, and the marker and its attachment SHALL be one: deleting the marker SHALL remove the attachment, and removing the attachment by its remove mark, Clear Attachments or backspace at the start of the text SHALL remove the marker.

#### Scenario: Backspace over the marker
- **WHEN** the input holds `look at ` and the marker of `pasted text`, with the cursor after the marker, and the user presses backspace
- **THEN** the input holds `look at `, and the attachment row no longer holds `pasted text`

#### Scenario: Removing the attachment
- **WHEN** the user presses `pasted text`'s remove mark in the attachment row
- **THEN** its marker is gone from the input, and the text around it is unchanged

#### Scenario: Writing around it
- **WHEN** the input holds the marker of `pasted text` alone, and the user presses left and types `see `
- **THEN** the input holds `see ` followed by the marker

### Requirement: A marker and the prompt on its way
A marker deleted while its prompt is on its way SHALL leave the row but not change that prompt, and a paste made after enter SHALL wait for the next prompt. A Brindle command with a marker in the input SHALL NOT run, and the reason SHALL be said beside the input.

#### Scenario: Deleted while it is sent
- **WHEN** the prompt `look at `, a marker, ` now` is being sent and the user deletes the marker
- **THEN** the row no longer holds the attachment, the agent receives the prompt with the attachment at its place, and a refusal doesn't bring the attachment back

#### Scenario: Pasted after enter, held
- **WHEN** the user presses enter on a prompt held until the agent starts, then pastes 300 lines
- **THEN** the held prompt goes with its own attachment alone, and the new marker and attachment stay for the next prompt

#### Scenario: A command with a marker
- **WHEN** the input holds a marker and `/exit`, and the user presses enter
- **THEN** the zone stays open, the input and its attachment stay, and the line beside the input says a command takes no pasted text

### Requirement: Pasting again inserts the text
When the user pastes the same text again right after a paste that attached it, with no other key, cursor move or pointer press in between, the marker SHALL be replaced by the text, inserted as an ordinary paste, and the attachment SHALL be removed. When the inserted text would leave the input over 256 KiB, the second paste SHALL change nothing, and the notice line SHALL say the attachment stays because the prompt would pass the bound.

#### Scenario: Pasted twice
- **WHEN** the user pastes 300 lines into an input holding `look at `, then pastes again at once
- **THEN** the input holds `look at ` followed by the 300 lines, and the attachment row is empty

#### Scenario: Something in between
- **WHEN** the user pastes 300 lines, presses right, and pastes again
- **THEN** the input holds two markers, `pasted text` and `pasted text 2`

#### Scenario: Too long to insert
- **WHEN** the input holds 250 KiB of text, the user pastes 8 KiB that are attached, then pastes again at once
- **THEN** the marker and the attachment stay, and the notice line says inserting `pasted text` would pass the 256 KiB a prompt's text takes

### Requirement: A held paste key adds nothing more
A paste made as a held key repeats, within 100 ms of the paste before it, SHALL do nothing after a large paste, neither inserting the text nor attaching it again. The first repeat comes after the system's repeat delay and is a second paste, which inserts the text; the repeats after it do nothing for as long as the key is held. A small paste SHALL repeat as it always did.

#### Scenario: A held key
- **WHEN** the user pastes 300 lines, then holds the paste key so that it repeats every 30 ms for a second after the first repeat
- **THEN** the input holds the 300 lines once, and nothing is attached

### Requirement: A large paste that can't be attached is said
A large paste that can't be attached SHALL be refused on the window's notice line, and nothing SHALL be inserted or attached: pasted text over 5 MiB, named with its size and the 5 MiB limit, and a paste while the input holds 8 attachments, saying a prompt takes at most 8. While the prompt input takes no text, a paste SHALL neither insert nor attach anything.

#### Scenario: Too long to attach
- **WHEN** the user pastes 6 MiB of text into the prompt input
- **THEN** the input and its attachments are unchanged, and the notice line says the pasted text is 6 MiB and an attachment takes at most 5 MiB

#### Scenario: A ninth attachment
- **WHEN** the prompt input holds 8 attachments and the user pastes 300 lines of text
- **THEN** 8 attachments remain, the input's text is unchanged, and the notice line says a prompt takes at most 8 attachments

#### Scenario: A read-only input
- **WHEN** the prompt input is read-only while the agent can't take prompts, and the user pastes 300 lines of text
- **THEN** nothing is inserted or attached

### Requirement: A placed attachment in the conversation
A user message whose attachment has a place in its text SHALL show that attachment's marker at its place, reading its name and size, and SHALL NOT list it again under the text. A press on the marker SHALL open the attachment as a press on a listed one does. The agent SHALL receive the text before the marker, the attachment, then the text after.

#### Scenario: Sent with a marker
- **WHEN** the user sends `look at `, the marker of `pasted text` holding 21 KiB, and ` and fix it`
- **THEN** the user message reads `look at `, a marker `pasted text · 21 KiB`, then ` and fix it`, with no attachment listed under it, and the agent receives `look at `, the pasted text, then ` and fix it`

#### Scenario: Opened from the marker
- **WHEN** the user presses that marker in the user message
- **THEN** the attachment opens as a listed text attachment does

## MODIFIED Requirements

### Requirement: Pasting an image
Pasting into an agent zone's prompt input with an image on the clipboard and no text SHALL attach the image. Text on the clipboard SHALL be pasted as "A large paste becomes a text attachment" says, whether or not an image is there too. The `agent_paste_image` action SHALL attach the clipboard's image whatever else it holds, and the command palette SHALL list it as Paste Image while an agent zone is active. An image that can't be attached, or no image, SHALL be said on the notice line.

#### Scenario: A screenshot on the clipboard
- **WHEN** the clipboard holds a PNG screenshot and no text, and the user pastes into the prompt input
- **THEN** the prompt input shows an image attachment, and its text is unchanged

#### Scenario: Text and an image
- **WHEN** the clipboard holds both text and an image, and the user pastes
- **THEN** the text is inserted and nothing is attached, and Paste Image then attaches the image

#### Scenario: A type that can't be attached
- **WHEN** the clipboard holds a TIFF image and the user runs Paste Image
- **THEN** nothing is attached, and the notice line says PNG, JPEG, GIF and WebP images can be attached

#### Scenario: No image
- **WHEN** the clipboard holds only text and the user runs Paste Image
- **THEN** nothing is attached, and the notice line says the clipboard holds no image

### Requirement: Attachments in the prompt input
An agent zone SHALL show the attachments waiting to go with the next prompt as a row of items above the prompt input's text, each with its kind, its name and, for text, its size. Sending the prompt SHALL send them with it and clear them once the server accepts it; one attached after the send started SHALL stay for the next prompt, and a refused prompt SHALL keep its attachments. Blank text SHALL NOT be sent, unless it holds a pasted attachment's marker. The items SHALL NOT be keyboard stops.

#### Scenario: Sent with the prompt
- **WHEN** the prompt input holds one text attachment and the user types `why?` and presses enter
- **THEN** the agent receives the prompt with the attachment, and the input has neither text nor attachments

#### Scenario: Attached during the send
- **WHEN** a prompt's text attachment is still being sent to the server and the user attaches the file `late.rs`
- **THEN** the prompt goes without `late.rs`, which is still in the prompt input's row once the prompt is accepted

#### Scenario: Attachments need words
- **WHEN** the prompt input holds an attachment and no text, and the user presses enter
- **THEN** nothing is sent, and the attachment stays

#### Scenario: A marker alone
- **WHEN** the prompt input holds only the marker of a pasted attachment, and the user presses enter
- **THEN** the agent receives the attachment alone, with no text

#### Scenario: Refused
- **WHEN** the server refuses a prompt that has an attachment
- **THEN** the text and the attachment both stay, with the reason beside the input

### Requirement: File mentions
When the word around the prompt input's cursor starts with `@`, at the start of the text or after whitespace or a pasted attachment's marker, and the rest holds only letters, digits and `.`, `_`, `-`, `/`, `\`, `~` or `+`, an agent zone SHALL list the matching files of the session's working directory, on the agent's host, above the input, by relative paths. The list SHALL follow the text as typed, and SHALL NOT show when no file matches.

#### Scenario: Typing a mention
- **WHEN** the session's directory holds `src/main.rs`, `docs/main.md` and `README.md`, and the user types `look at @mai`
- **THEN** the list shows `src/main.rs` and `docs/main.md`, the first highlighted, and not `README.md`

#### Scenario: An e-mail address
- **WHEN** the user types `mail me@main`
- **THEN** no list shows

#### Scenario: No match
- **WHEN** the user types `@zzzz` and no path matches it
- **THEN** no list shows

#### Scenario: Slash commands first
- **WHEN** the agent offers the command `compact` and the user types `/co`
- **THEN** the slash command list shows, and no file is looked for

#### Scenario: Against a marker
- **WHEN** the input holds the marker of a pasted attachment and the user types `@mai` right after it
- **THEN** the list shows the files that match `mai`

### Requirement: Attachments in the conversation
A user message SHALL list its attachments under its text, inside its bubble, each as an attachment: a link with its name and its path, a text attachment with its name and size, an image with its name, type and size; one with a place in the text is shown there instead (requirement "A placed attachment in the conversation"). They SHALL add no keyboard stop. A waiting or held prompt's row SHALL say how many attachments it has.

#### Scenario: Shown with the message
- **WHEN** the user sends `why?` with a text attachment `cargo test` and a link to `src/main.rs`
- **THEN** the user message shows `why?`, an attachment `cargo test` with its size, and `src/main.rs`

#### Scenario: One bubble with its attachment
- **WHEN** the user sends `hi` with an image attachment `shot.png`
- **THEN** one bubble holds `hi` and, under it, the attachment `shot.png`, its left edge at one x beside both
