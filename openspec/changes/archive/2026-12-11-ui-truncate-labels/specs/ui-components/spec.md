# Spec Delta

## ADDED Requirements

### Requirement: Tab trigger label at the maximum width
A tab trigger whose label is too long for its maximum width SHALL be exactly its maximum width, with the label on one line cut with an ellipsis, whatever the label's text, so triggers with long labels line up and don't change width as their labels change.

#### Scenario: Label longer than the maximum
- **WHEN** a trigger's label is wider than the trigger's maximum width, in a list with room for more
- **THEN** the trigger is exactly its maximum width and its label is one line ending in an ellipsis

#### Scenario: Another long label
- **WHEN** that trigger's label changes to another text too long for it
- **THEN** the trigger keeps exactly its maximum width

## MODIFIED Requirements

### Requirement: Text wraps at its container's width
A component's text that may wrap SHALL wrap only at the width its container gives it, whatever the text measured before in the same frame and whatever width the container had in the frame before. A one-line label SHALL stay on one line, giving way with an ellipsis rather than wrapping, and SHALL be cut at the width its row gives it, under the same two conditions.

#### Scenario: Reason line in a narrow input
- **WHEN** a prompt input 240 pixels wide shows the reason `connecting to the terminal server`
- **THEN** the reason wraps at the input's width, its first line holding at least the word `connecting`, and no line holds a single letter

#### Scenario: After the width changes
- **WHEN** a prompt input showing a reason is drawn 600 pixels wide and then, in the next frame, 240 pixels wide
- **THEN** the reason wraps at 240 pixels as it would have had it been drawn at that width first

#### Scenario: A label in a row that narrows
- **WHEN** a card header whose title fits is drawn 600 pixels wide and then, in the next frame, 160 pixels wide
- **THEN** the title is one line cut with an ellipsis inside the header, its actions whole at the header's end, as it would have been had it been drawn at that width first

#### Scenario: A label in a row that widens
- **WHEN** a card header is drawn 160 pixels wide, its title cut, and then, in the next frame, 600 pixels wide
- **THEN** the title shows whole, with no ellipsis
