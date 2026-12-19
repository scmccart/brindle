# Spec Delta

## ADDED Requirements

### Requirement: Ctrl-enter submits a prompt input
Ctrl-enter in a prompt input SHALL ask the owner to submit when ready, as enter does, whatever an owner does with enter, and while a suggestion list shows. While an input method composes it SHALL NOT ask.

#### Scenario: Ctrl-enter
- **WHEN** a prompt input is ready and holds `hi`, and the user presses ctrl-enter
- **THEN** the owner is asked to submit

#### Scenario: Ctrl-enter when the owner takes enter
- **WHEN** the owner answers enter on `- a` with an edit, and the user presses ctrl-enter
- **THEN** the owner is asked to submit, and the text is unchanged


### Requirement: An owner's edit of the current line
As a Brindle addition, a prompt input's owner SHALL be able to take enter, tab and shift-tab on its text: given the key, the text and the selection, the owner returns one edit (a range, its new text and the cursor), applied as one change, or nothing, and the key then does what it does without an owner. While an input method composes, a suggestion list shows, or the text is read-only, the owner SHALL NOT be asked, so that tab and shift-tab never trap focus.

#### Scenario: The owner's edit
- **WHEN** the owner answers enter on `- a` with the edit inserting `\n- ` at the end, and the user presses enter
- **THEN** the textarea holds `- a\n- ` with the cursor at its end, and the owner is not asked to submit

#### Scenario: The owner declines
- **WHEN** the owner answers tab with nothing, and the user presses tab
- **THEN** focus moves to the next keyboard stop, and the text is unchanged

#### Scenario: Composing
- **WHEN** an input method is composing in the textarea and the user presses enter
- **THEN** the owner is not asked, and the composition takes the key

#### Scenario: A read-only input
- **WHEN** the prompt input is disabled and the user presses tab or shift-tab
- **THEN** the owner is not asked, and focus moves to the next or previous keyboard stop
