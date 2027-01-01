## ADDED Requirements

### Requirement: Context usage rows fit the card
A row of a context usage's card SHALL show its name and its value on one line when both fit the card's width, and otherwise the value on a line of its own under the name. No text of a row SHALL pass the card's padding, and the card's width SHALL NOT follow its rows.

#### Scenario: A short limit
- **WHEN** the owner gives the limit `Week` with `81% · resets 2d`
- **THEN** both are on one line, the value at its end

#### Scenario: A long limit
- **WHEN** the owner gives a limit whose name and value together are wider than the card, such as `Gemini Models Week` with `2% · resets 6d` in a wide font
- **THEN** the value is under the name, over the limit's bar, and both are inside the card
