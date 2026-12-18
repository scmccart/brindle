## ADDED Requirements

### Requirement: A long paste becomes a text attachment
When pasting text into an agent zone's prompt input would leave it holding more than 256 KiB, counted as the server counts a prompt, the pasted text SHALL be attached whole as a text attachment instead of being inserted, whatever else the clipboard holds. The input's text and selection SHALL stay as they were, and the window's notice line SHALL give the paste's size, the 256 KiB bound and the attachment's name. A paste within 256 KiB SHALL insert as before.

#### Scenario: A long log
- **WHEN** the prompt input holds `why?` and the user pastes 300 KiB of text
- **THEN** the input still holds `why?`, the attachment row shows a text attachment `pasted text` of 300 KiB, and the notice line says the pasted text is over the 256 KiB a prompt's text takes and is attached as `pasted text`

#### Scenario: A short paste
- **WHEN** the user pastes 2 KiB of text into an empty prompt input
- **THEN** the text is inserted, and nothing is attached

#### Scenario: The paste that passes the bound
- **WHEN** the prompt input holds 200 KiB of text and the user pastes 100 KiB more
- **THEN** the 100 KiB are attached as `pasted text`, and the input still holds its 200 KiB

#### Scenario: Replacing a selection
- **WHEN** the prompt input holds 250 KiB of text with 50 KiB of it selected, and the user pastes 40 KiB
- **THEN** the 40 KiB replace the selection, and nothing is attached

#### Scenario: Control characters count as the server counts them
- **WHEN** the prompt input is empty and the user pastes 90 KiB of escape characters, which the server would count as 270 KiB
- **THEN** the paste is attached as `pasted text`, not inserted

#### Scenario: Long text and an image
- **WHEN** the clipboard holds 300 KiB of text and an image, and the user pastes into an empty prompt input
- **THEN** the text is attached as `pasted text`, the image is not attached, and Paste Image then attaches the image

#### Scenario: Sent with the prompt
- **WHEN** the user pastes 300 KiB of text into a prompt input holding `why?`, then presses enter
- **THEN** the agent receives the prompt `why?` with the whole 300 KiB as a text attachment, and the conversation's user message lists `pasted text` with its size

### Requirement: A pasted attachment's name
A pasted text attachment SHALL be named `pasted text`. When the prompt input's attachments already hold one of that name, it SHALL be named `pasted text 2`, then `pasted text 3`, taking the first number no attachment of the draft holds.

#### Scenario: Two long pastes
- **WHEN** the user pastes 300 KiB of text twice into an empty prompt input
- **THEN** the attachment row shows `pasted text` and `pasted text 2`, and the input is empty

#### Scenario: After a removal
- **WHEN** the row holds `pasted text 2` alone, and the user pastes 300 KiB of text
- **THEN** the new attachment is named `pasted text`

### Requirement: A long paste that can't be attached is said
A long paste that can't be attached SHALL be refused on the window's notice line, and nothing SHALL be inserted or attached: pasted text over 5 MiB, named with its size and the 5 MiB limit, and a paste while the input holds 8 attachments, saying a prompt takes at most 8. While the prompt input takes no text, a paste SHALL neither insert nor attach anything.

#### Scenario: Too long to attach
- **WHEN** the user pastes 6 MiB of text into the prompt input
- **THEN** the input and its attachments are unchanged, and the notice line says the pasted text is 6 MiB and an attachment takes at most 5 MiB

#### Scenario: A ninth attachment
- **WHEN** the prompt input holds 8 attachments and the user pastes 300 KiB of text
- **THEN** 8 attachments remain, the input's text is unchanged, and the notice line says a prompt takes at most 8 attachments

#### Scenario: A read-only input
- **WHEN** the prompt input is read-only while the agent can't take prompts, and the user pastes 300 KiB of text
- **THEN** nothing is inserted or attached
