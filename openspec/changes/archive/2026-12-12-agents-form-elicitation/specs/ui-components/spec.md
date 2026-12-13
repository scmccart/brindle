# Spec Delta

## ADDED Requirements

### Requirement: Fields
A field SHALL show a label over its control, a muted description under the label when it has one, and its error under the control when it has one. A field set SHALL group fields under a legend. A required field's label SHALL end with a mark that says so, and the control SHALL be named by the label.

#### Scenario: Label, description and error
- **WHEN** a field labelled `Name` with the description `Your full name` holds an input and the error `Required`
- **THEN** `Name` shows above the input, `Your full name` under the label, and `Required` under the input in the destructive colour

#### Scenario: A field set
- **WHEN** a field set with the legend `Targets` holds three checkbox fields
- **THEN** the legend shows above the three fields

### Requirement: Choice previews
As a Brindle addition, a choice preview SHALL lay out its owner's choice list (a radio group or a group of checkboxes) with a card beside it, or below it when its owner says the area is narrow, the card holding the owner's preview content. A radio group SHALL tell its owner which item has keyboard focus as it moves, so the owner can say which item's preview shows.

#### Scenario: Focus moves
- **WHEN** a radio group in a choice preview has focus on `Grid` and the user presses down
- **THEN** the owner is told focus moved to `List`, and the card shows what the owner gives for `List`

#### Scenario: Narrow
- **WHEN** the owner says the area is narrow
- **THEN** the card shows below the choice list

### Requirement: An "Other" row with an inline input
As a Brindle addition, a radio group and a checkbox group SHALL be able to end with an `Other` row holding a text input inline after its label. Typing in the input SHALL choose or check the row. The input SHALL be its own keyboard stop after the group.

#### Scenario: Typing chooses the row
- **WHEN** a radio group with an `Other` row has `Small` chosen and the user types `Huge` in the row's input
- **THEN** the owner is asked to choose `Other`, and the input holds `Huge`
