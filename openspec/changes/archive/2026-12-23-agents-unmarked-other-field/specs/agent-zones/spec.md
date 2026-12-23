# Spec Delta

## MODIFIED Requirements

### Requirement: An "Other" answer
A select with a custom-answer field SHALL show `Other` as its last option with a text input inline in that row. In a single-select, choosing `Other` SHALL deselect the other options and send the typed text as the custom field's value with no value for the select. In a multi-select, `Other` SHALL be one more checkbox whose typed text is sent beside the checked options. A text field that is no select's custom answer, marked or found without a mark, SHALL be an ordinary text field.

#### Scenario: Typing another answer
- **WHEN** a single-select offers `Postgres` and `SQLite` with a custom-answer field, and the user chooses `Other`, types `Redis` and submits
- **THEN** the agent receives the custom field's value `Redis` and no value for the select, and the summary row reads the select's title with `Redis`

#### Scenario: Another answer beside checked options
- **WHEN** a multi-select offers `Linux` and `Windows` with a custom-answer field, and the user checks `Linux`, types `BSD` in the `Other` row and submits
- **THEN** the agent receives `Linux` for the select and `BSD` as the custom field's value

#### Scenario: Six questions with an Other field each
- **WHEN** an agent without custom-answer marks asks six questions, each a select `q1` to `q6` followed by a text field `q1_other` to `q6_other` titled `Other`
- **THEN** the card shows `1 of 6`, six step tabs named for the questions and `Review`, each page ends in its `Other` row, and the review has six rows

#### Scenario: Other alone, and a pick with Other
- **WHEN** the user types `teal` in the `Other` row of a single-choice question and submits, and another time picks `Blue` and types `teal` in its `Add a note` box
- **THEN** the agent receives `q1_other` `teal` with no `q1` the first time, and `q1` `1` with `q1_other` `teal` the second, and the review row reads `Blue (note: teal)` the second time
