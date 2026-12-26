## MODIFIED Requirements

### Requirement: Response table copy buttons
Given an owner that takes table copies, a response SHALL draw two buttons below each table's frame, outside it, `Copy Markdown` and `Copy HTML`, which ask the owner to copy that table in that form. The frame SHALL hold only the table. The buttons SHALL be always shown, take no keyboard focus, and wrap in a table narrower than both. Without such an owner, none SHALL be drawn.

#### Scenario: Asked of the owner
- **WHEN** a response holds two tables and the user presses the second one's `Copy HTML`
- **THEN** the owner is asked once, for the second table, as HTML

#### Scenario: A table drawn in pieces
- **WHEN** a long table is drawn as several pieces
- **THEN** only the last piece has the buttons, below its frame

#### Scenario: Below the frame
- **WHEN** a response holds a table and an owner for table copies
- **THEN** the frame's first row is the table's head, and both buttons lie under the frame, small muted text with no background or border, their text at the frame's left edge

#### Scenario: Under the pointer
- **WHEN** the pointer is over a button
- **THEN** its text is brighter and it has no background

#### Scenario: No owner
- **WHEN** a response is given no owner for table copies
- **THEN** its tables are drawn as before, with no buttons below them

#### Scenario: A narrow zone
- **WHEN** a table is 160 pixels wide
- **THEN** both buttons show whole, one under the other, below the table's frame
