# Spec Delta

## MODIFIED Requirements

### Requirement: An agent message has no bubble
An agent message SHALL be drawn with no bubble around it: its text starts at the conversation's start and wraps at the conversation's width, however many Markdown blocks it holds. A user message SHALL be one bubble whatever its size, in the muted colours at the conversation's end, as wide as its widest line up to four fifths of the conversation's width, holding its blank lines as blank lines; its start (inner) edge SHALL be at one x beside every line.

#### Scenario: A short paragraph above a long one
- **WHEN** the agent's message is `Hi.`, a blank line, and a paragraph longer than the zone is wide
- **THEN** `Hi.` and the paragraph start at the same left edge with no surface or border around them, and the paragraph wraps at the conversation's width

#### Scenario: A code block in a message
- **WHEN** the agent's message is a sentence followed by a fenced code block labelled `rust`
- **THEN** the sentence is plain text at the conversation's start, the code block below it is framed as a code block, and the label `rust` shows on one line in its header

#### Scenario: A long line, a blank line and a short line
- **WHEN** the user sends a line longer than the zone is wide, a blank line, and `ok`
- **THEN** one bubble four fifths of the conversation's width holds the wrapped line, the blank line and `ok`, its left edge at the same x beside all three with no step, and all four corners rounded

#### Scenario: Two short lines of different lengths
- **WHEN** the user sends `a short line`, a blank line, and `ok`
- **THEN** one bubble as wide as `a short line` and its padding holds both lines and the blank line, its left edge at the same x beside `a short line` and `ok`

#### Scenario: A short user message
- **WHEN** the user sends `hi`
- **THEN** the user's bubble is as wide as `hi` and its padding, at the conversation's end, on the muted colour

### Requirement: Attachments in the conversation
A user message SHALL list its attachments under its text, inside its bubble, each as an attachment: a link with its name and its path, a text attachment with its name and size, an image with its name, type and size. They SHALL add no keyboard stop. A waiting or held prompt's row SHALL say how many attachments it has.

#### Scenario: Shown with the message
- **WHEN** the user sends `why?` with a text attachment `cargo test` and a link to `src/main.rs`
- **THEN** the user message shows `why?`, an attachment `cargo test` with its size, and `src/main.rs`

#### Scenario: One bubble with its attachment
- **WHEN** the user sends `hi` with an image attachment `shot.png`
- **THEN** one bubble holds `hi` and, under it, the attachment `shot.png`, its left edge at one x beside both

## ADDED Requirements

### Requirement: A very long user message
A user message past 200 lines or 16 KiB SHALL be shown in its one bubble up to that limit, cut at a line break, or within a line longer than the limit, followed inside the same bubble by how many lines are left and a `Show whole message` button, a keyboard stop, above its attachments. The button SHALL open the zone's sheet showing the whole message, which scrolls and can be selected and copied; escape SHALL close it, focus going back to the button.

#### Scenario: Trimmed in the bubble
- **WHEN** the user sends 1,000 lines of 40 characters with a text attachment
- **THEN** one bubble shows the first 200 lines, `800 more lines`, a `Show whole message` button and the attachment, its left edge at one x beside all of them

#### Scenario: Not trimmed
- **WHEN** the user sends 200 short lines
- **THEN** the bubble shows all 200 lines and no `Show whole message` button

#### Scenario: One very long line
- **WHEN** the user sends a single 40 KiB line
- **THEN** the bubble shows its first 16 KiB, wrapped, then `1 more line` and the `Show whole message` button

#### Scenario: The whole message from the keyboard
- **WHEN** the user tabs to a trimmed message's `Show whole message` and presses enter
- **THEN** the zone's sheet opens titled `Your message` with the whole text, scrolled to its start, and focus in the sheet

#### Scenario: Closing the sheet
- **WHEN** the message's sheet is open and the user presses escape
- **THEN** the sheet closes and focus is on that message's `Show whole message`

#### Scenario: Selecting and copying in the sheet
- **WHEN** the user drags over three lines of the message in its sheet and copies
- **THEN** the clipboard holds those three lines, and a selection in the conversation was cleared by the press

#### Scenario: Copying the whole message
- **WHEN** the user presses the sheet's `Copy` button
- **THEN** the clipboard holds the whole message, not only its first 200 lines
