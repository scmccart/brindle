## MODIFIED Requirements

### Requirement: Prompt input footer items
Given footer items, a prompt input SHALL show them under its textarea as small labels separated by a middle dot, each asking the owner, with its key, on a primary press. They SHALL NOT be keyboard stops, and a prompt input given no items and no footer note SHALL show no footer.

#### Scenario: Items
- **WHEN** the owner gives footer items `Auto`, `Opus` and `Medium`
- **THEN** the footer shows `Auto · Opus · Medium`, and pressing `Opus` asks the owner with that item's key

#### Scenario: Tab skips them
- **WHEN** the textarea has focus and the user presses tab
- **THEN** focus doesn't land on a footer item

## ADDED Requirements

### Requirement: Prompt input footer note
Given a footer note, a prompt input SHALL show its text at the end of the footer row, after any footer items, in the muted colour or, for a warning note, the theme's warning colour. A press on it SHALL ask the owner nothing, and it SHALL NOT be a keyboard stop. A note with no items SHALL show the footer row with the note alone.

#### Scenario: Beside the items
- **WHEN** the owner gives footer items `Auto` and `Opus` and the note `Context 7% · 29.8k/400k`
- **THEN** the footer shows `Auto · Opus` and, at the row's end, the note, muted

#### Scenario: A warning
- **WHEN** the owner gives the warning note `Context 85% · 340k/400k` and no items
- **THEN** the footer row shows only the note, in the warning colour

#### Scenario: Pressed
- **WHEN** the user presses the note
- **THEN** the owner is asked nothing, and focus stays where it was
