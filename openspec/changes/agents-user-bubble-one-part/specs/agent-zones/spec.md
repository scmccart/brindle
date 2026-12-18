# Spec Delta

## MODIFIED Requirements

### Requirement: An agent message has no bubble
An agent message SHALL be drawn with no bubble around it: its text starts at the chat's start and wraps at the chat's width, however many Markdown blocks it holds. A user message SHALL be one bubble in the muted colours at the chat's end, as wide as its text up to four fifths of the chat's width, holding its blank lines as blank lines; its start and end edges SHALL be straight from its top to its bottom. A user message past 4 KiB MAY be drawn in parts, each four fifths of the chat's width.

#### Scenario: A short paragraph above a long one
- **WHEN** the agent's message is `Hi.`, a blank line, and a paragraph longer than the zone is wide
- **THEN** `Hi.` and the paragraph start at the same left edge with no surface or border around them, and the paragraph wraps at the chat's width

#### Scenario: A code block in a message
- **WHEN** the agent's message is a sentence followed by a fenced code block labelled `rust`
- **THEN** the sentence is plain text at the chat's start, the code block below it is framed as a code block, and the label `rust` shows on one line in its header

#### Scenario: A short user message
- **WHEN** the user sends `hi`
- **THEN** the user's bubble is as wide as `hi` and its padding, at the chat's end, on the muted colour

#### Scenario: A long line, a blank line and a short line
- **WHEN** the user sends a line longer than the zone is wide, a blank line, and `ok`
- **THEN** one bubble four fifths of the chat's width holds the wrapped line, a blank line and `ok`, its start and end edges straight and all four corners rounded

#### Scenario: A message past 4 KiB
- **WHEN** the user sends 6 KiB of text in short lines
- **THEN** every part of its bubble is four fifths of the chat's width, starting and ending at the same edges

### Requirement: Attachments in the conversation
A user message SHALL list its attachments under its text, inside its bubble, each as an attachment: a link with its name and its path, a text attachment with its name and size, an image with its name, type and size. They SHALL add no keyboard stop. A waiting or held prompt's row SHALL say how many attachments it has.

#### Scenario: Shown with the message
- **WHEN** the user sends `why?` with a text attachment `cargo test` and a link to `src/main.rs`
- **THEN** the user message shows `why?`, an attachment `cargo test` with its size, and `src/main.rs`

#### Scenario: One bubble with its attachment
- **WHEN** the user sends `hi` with an image attachment `shot.png`
- **THEN** one bubble holds `hi` and, under it, the attachment `shot.png`, with straight edges
