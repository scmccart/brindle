## ADDED Requirements

### Requirement: Response table copy buttons
Given an owner that takes table copies, a response SHALL draw a header above each table's head, inside its frame, holding at its end two ghost buttons, `Copy Markdown` and `Copy HTML`, which ask the owner to copy that table in that form. The buttons SHALL take no keyboard focus, and SHALL wrap in a table narrower than both. Without such an owner, no header SHALL be drawn.

#### Scenario: Asked of the owner
- **WHEN** a response holds two tables and the user presses the second one's `Copy HTML`
- **THEN** the owner is asked once, for the second table, as HTML

#### Scenario: A table drawn in pieces
- **WHEN** a long table is drawn as several pieces
- **THEN** only the first piece has the buttons

#### Scenario: No owner
- **WHEN** a response is given no owner for table copies
- **THEN** its tables are drawn as before, with no header above the head

#### Scenario: A narrow zone
- **WHEN** a table is 160 pixels wide
- **THEN** both buttons show whole, one under the other, inside the table's frame
