## MODIFIED Requirements

### Requirement: Prompt input footer note
Given a footer note, a prompt input SHALL show its text at the end of the footer row, after any footer items, in the muted colour or, for a warning note, the theme's warning colour. A note given as several parts SHALL show them in order separated by a middle dot, each part in its own tone. A press on it SHALL ask the owner nothing, and it SHALL NOT be a keyboard stop. A note with no items SHALL show the footer row with the note alone.

#### Scenario: Beside the items
- **WHEN** the owner gives footer items `Auto` and `Opus` and the note `Context 7% · 29.8k/400k`
- **THEN** the footer shows `Auto · Opus` and, at the row's end, the note, muted

#### Scenario: A warning
- **WHEN** the owner gives the warning note `Context 85% · 340k/400k` and no items
- **THEN** the footer row shows only the note, in the warning colour

#### Scenario: Parts in their own tones
- **WHEN** the owner gives a note of the muted part `Context 7% · 29.8k/400k` and the warning part `Week 81% · resets 2d`
- **THEN** the footer row ends with `Context 7% · 29.8k/400k · Week 81% · resets 2d`, the first part muted and the second in the warning colour

#### Scenario: Pressed
- **WHEN** the user presses the note
- **THEN** the owner is asked nothing, and focus stays where it was
