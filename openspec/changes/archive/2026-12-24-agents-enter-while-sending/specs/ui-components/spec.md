## ADDED Requirements

### Requirement: Enter in a submitted prompt input
Enter and ctrl-enter in a prompt input whose status is submitted SHALL ask the owner to submit, as they do while it is ready, so that an owner can remember what comes behind a prompt on its way. The submit button SHALL stay disabled meanwhile. Blank text SHALL ask nothing.

#### Scenario: Enter behind a prompt
- **WHEN** a prompt input's status is submitted, it holds `one two`, and the user presses enter
- **THEN** the owner is asked to submit, and the text is unchanged

#### Scenario: The button
- **WHEN** a prompt input's status is submitted and the user clicks its button
- **THEN** the owner is asked nothing

## MODIFIED Requirements

### Requirement: Ctrl-enter submits a prompt input
Ctrl-enter in a prompt input SHALL ask the owner to submit whenever enter would, whatever an owner does with enter, and while a suggestion list shows. While an input method composes it SHALL NOT ask.

#### Scenario: Ctrl-enter
- **WHEN** a prompt input is ready and holds `hi`, and the user presses ctrl-enter
- **THEN** the owner is asked to submit

#### Scenario: Ctrl-enter when the owner takes enter
- **WHEN** the owner answers enter on `- a` with an edit, and the user presses ctrl-enter
- **THEN** the owner is asked to submit, and the text is unchanged
