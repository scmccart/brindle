## ADDED Requirements

### Requirement: Inline attachment tokens
A token in a text area, and a placed attachment in a message's text, SHALL be drawn inline as a compact attachment: its icon and its label, cut with an ellipsis past the line's width, in a rounded box no taller than the text's line, with no remove action. It SHALL wrap as one unit, never split across lines, and its accessible name SHALL be its label.

#### Scenario: In a text area
- **WHEN** a textarea holds `look at ` and a token labelled `pasted text · 300 lines`
- **THEN** the token is drawn after `look at ` as a compact attachment with a text icon and the label `pasted text · 300 lines`

#### Scenario: At a line's end
- **WHEN** a token doesn't fit in what is left of its line
- **THEN** it is drawn whole at the start of the next line
