## ADDED Requirements

### Requirement: Pending prompt input footer items
A footer item the owner gives as pending SHALL be drawn as a disabled control is, at half opacity with no hover, and a press on it SHALL ask the owner nothing. It SHALL keep its place among the other items, and SHALL NOT be a keyboard stop.

#### Scenario: A pending item
- **WHEN** the owner gives a footer item `plan` as pending, and the user presses it
- **THEN** the footer shows `plan` at half opacity, and the owner is asked nothing

#### Scenario: No longer pending
- **WHEN** the owner then gives the same item as not pending, and the user presses it
- **THEN** it is drawn as the other items are, and the owner is asked with its key
