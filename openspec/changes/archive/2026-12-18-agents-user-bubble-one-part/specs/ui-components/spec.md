# Spec Delta

## MODIFIED Requirements

### Requirement: Messages
A message SHALL show one turn: the person's as one muted bubble at the row's end holding its text and attachments, as wide as its widest line up to 4/5 of the row; the other side's with no bubble, filling the row from its start. A message drawn in parts SHALL give every part the same width and start. It SHALL keep its text's line breaks and wrap long lines, and MAY carry a footer of actions under its content, always shown, as small ghost icon buttons with tooltips.

#### Scenario: Two sides
- **WHEN** a person's message and an agent's message are shown
- **THEN** the person's bubble sits at the end in the muted colours, and the agent's text at the start on no surface

#### Scenario: The other side fills the row
- **WHEN** an agent's message holding a paragraph wider than the row is shown in a row 600 pixels wide
- **THEN** the paragraph wraps at the row's width, with no border or fill around it

#### Scenario: The person's bubble fits its text
- **WHEN** a person's message holding only the word `ok` is shown in a row 600 pixels wide
- **THEN** its bubble is narrower than half the row and sits at the row's end

#### Scenario: Parts of different lengths
- **WHEN** an agent's message is drawn in two parts, the first the word `short` and the second a paragraph wider than the row
- **THEN** both parts start at the row's start, and the paragraph wraps at the row's width

#### Scenario: A short line after a long one
- **WHEN** a person's message holding a paragraph wider than the row, a blank line and the word `ok` is shown in a row 600 pixels wide
- **THEN** it is one bubble 480 pixels wide ending at the row's end, its left edge at the same x beside the paragraph and `ok`

#### Scenario: Actions in the footer
- **WHEN** an agent's message carries a copy action and the pointer is elsewhere
- **THEN** the copy button shows under the message's content
