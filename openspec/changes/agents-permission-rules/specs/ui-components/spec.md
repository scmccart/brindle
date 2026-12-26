## ADDED Requirements

### Requirement: A text area in the code font
A text area SHALL be able to draw its text and placeholder in a code font its owner gives, at the text area's own size, with every other part as without one.

#### Scenario: A filter
- **WHEN** an owner gives a text area the code font and the text `runs("cargo test")`
- **THEN** the text is drawn in that font, and the frame, its padding, and its focus ring are those of any text area
