## ADDED Requirements

### Requirement: A confirmation's long actions wrap
A requested confirmation's action buttons SHALL wrap a label that is wider than the row on as many lines as it takes, up to six, the last cut with an ellipsis, in a button never wider than the row and as tall as its lines. A label that fits on one line SHALL be drawn as before, in the size's height, side by side with the others. A label of more than 100 characters SHALL have a tooltip with its text, wrapped at 20rem and cut at 800 characters, and a button SHALL be named by its whole label.

#### Scenario: A label wider than the row
- **WHEN** a confirmation 400 pixels wide has the actions `No`, a label of 198 characters, and a label of 5,000
- **THEN** the long labels' buttons are inside the row, the first taller than `No` and the second no more than six lines, and the last action is in the row under them

#### Scenario: Short labels
- **WHEN** a confirmation has the actions `No` and `Yes`
- **THEN** both buttons are as tall as the small size, side by side
