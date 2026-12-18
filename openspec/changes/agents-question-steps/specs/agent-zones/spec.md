# Spec Delta

## MODIFIED Requirements

### Requirement: Question cards
A waiting question SHALL be shown as a card in the chat: the agent's message as its title, its fields, and `Skip` and `Submit` buttons; a question of two or more fields SHALL show one field at a time (see "A question of several fields is asked one field at a time"). When the question names a tool call, the card SHALL stand in that call's place and the call's line SHALL NOT be shown; otherwise the card SHALL come at the chat's end.

#### Scenario: In its tool call's place
- **WHEN** the agent reports tool call `AskUserQuestion` and asks a question naming it
- **THEN** the chat shows the question card where the call's line was, and no line for the call

#### Scenario: Naming no tool call
- **WHEN** the agent asks a question naming no tool call
- **THEN** the card ends the chat

#### Scenario: One field
- **WHEN** the agent asks a question of one field `Name`
- **THEN** the card shows `Name`, `Skip` and `Submit`, with no step header and no `Back` or `Next`

### Requirement: Field errors
A field whose value breaks its rules (a required field left empty, a number out of bounds or not a number, text too short, too long or not of its format, too few or too many choices) SHALL show the reason under it once the user has left the field, pressed `Next` on its step, or pressed `Submit`. A card of one field SHALL disable `Submit` while its field breaks its rules; a card with steps SHALL hold the step instead.

#### Scenario: Out of bounds
- **WHEN** a question's only field is an integer between 1 and 10, it holds `11`, and the user tabs out of it
- **THEN** the field shows an error saying the value must be at most 10, and `Submit` is disabled

#### Scenario: Required and empty
- **WHEN** a question's only field is required and empty
- **THEN** `Submit` is disabled, and no error shows until the user leaves the field

#### Scenario: Next on a field that breaks its rules
- **WHEN** a question of three fields shows its first step, a required text field `Name` left empty, and the user presses `Next`
- **THEN** `Name` shows an error saying it is required, the card still shows `1 of 3`, and focus stays in `Name`

#### Scenario: Submit on a last field that breaks its rules
- **WHEN** a question of three fields shows its last step, a required text field `Reason` left empty, and the user presses `Submit`
- **THEN** nothing is sent, `Reason` shows an error saying it is required, and the card still shows `3 of 3`

### Requirement: Submitting and skipping a question
`Submit` SHALL send the card's values as the answer, every field's whichever step showed it, leaving out optional fields left empty. `Skip` SHALL send a skip for the whole question, on any step. Escape while focus is inside the card SHALL act as `Skip`. `Back` and `Next` SHALL only move between the question's steps. The card SHALL offer no other way to answer.

#### Scenario: Submit
- **WHEN** a question asks `Name` and the user types `Ada` and presses `Submit`
- **THEN** the agent receives `accept` with `Name`'s value `Ada`, and the card collapses to its summary row

#### Scenario: Escape skips
- **WHEN** focus is on a question card's field and the user presses escape
- **THEN** the agent receives `decline`, and the summary row reads `Skipped`

#### Scenario: Submit on the last step
- **WHEN** a question asks `Name`, `Editor` and `Confirm`, and the user types `Ada`, presses `Next`, picks `Vim`, presses `Next`, checks `Confirm` and presses `Submit`
- **THEN** the agent receives one `accept` holding `Name` `Ada`, `Editor` `vim` and `Confirm` true

#### Scenario: Skip on a middle step
- **WHEN** a question of three fields shows `2 of 3` and the user presses `Skip`
- **THEN** the agent receives `decline`, and the summary row reads `Skipped`

### Requirement: A focused question control is in view
When keyboard focus moves with tab or shift-tab onto a control of a question card that isn't wholly in view, the chat SHALL scroll the least distance that shows the control's field. When a question control has focus and the user scrolls its card wholly out of view, focus SHALL go back to the prompt input and the question SHALL stay waiting, its typed values and its step kept.

#### Scenario: Tab to a question below the view
- **WHEN** the user has scrolled up, a question arrives below the view, and the user presses tab in the prompt input
- **THEN** the chat scrolls to show the first control of the card's current step, focused

#### Scenario: Scrolled away
- **WHEN** a question's text field holding `Ada` has focus and the user scrolls the card out of view with the wheel
- **THEN** the prompt input has focus, and the field still holds `Ada`

#### Scenario: Scrolled away on a later step
- **WHEN** a question of three fields shows `2 of 3`, a control of it has focus, and the user scrolls the card out of view and back
- **THEN** the card still shows `2 of 3`, and tab from the prompt input reaches the second step's first control

## ADDED Requirements

### Requirement: A question of several fields is asked one field at a time
A question card of two or more fields SHALL show one field at a time, in the form's order, starting at the first: a step header, the step's field, then `Skip`, `Back` and `Next`, with `Submit` in `Next`'s place on the last step. Tab and shift-tab SHALL move only through the shown step's controls and the buttons. A card of one field SHALL have no steps.

#### Scenario: The first step
- **WHEN** the agent asks a question of fields `Name`, `Editor` and `Confirm`
- **THEN** the card shows the step header with `1 of 3`, the `Name` field alone, and `Skip`, a disabled `Back` and `Next`

#### Scenario: The last step
- **WHEN** the card of that question shows its third step
- **THEN** it shows `3 of 3`, the `Confirm` field alone, and `Skip`, `Back` and `Submit`, with no `Next`

#### Scenario: Tab stays in the step
- **WHEN** the card shows its first step and focus is on `Name`
- **THEN** tab moves focus to `Skip`, then `Next`, and never to `Editor` or `Confirm`

### Requirement: Moving between a question's steps
`Next`, or enter in the step's text input, SHALL show and focus the next step when the step's field breaks no rule (an optional field left empty breaks none). `Back` SHALL show and focus the previous step, and be disabled on the first. Moving SHALL keep every value. `Next` and `Submit` SHALL never be disabled; while the step's field breaks its rules they SHALL show its error and keep the step. Enter in a text input on the last step SHALL act as `Submit`.

#### Scenario: Next
- **WHEN** a question's first step holds `Ada` in `Name` and the user presses `Next`
- **THEN** the card shows `2 of 3` and `Editor`, with focus on `Editor`'s first option

#### Scenario: Enter advances
- **WHEN** focus is in `Name` holding `Ada` on the first step and the user presses enter
- **THEN** the card shows `2 of 3`, and nothing is sent to the agent

#### Scenario: An optional field left empty
- **WHEN** a question's first step is an optional text field left empty and the user presses `Next`
- **THEN** the card shows its second step, and no error shows

#### Scenario: Back keeps the answers
- **WHEN** the user typed `Ada` in `Name`, pressed `Next`, picked `Vim`, and presses `Back`
- **THEN** the card shows `1 of 3` with `Name` holding `Ada` and focused, and `Next` shows `Editor` with `Vim` still picked

### Requirement: A question's step header
A question card with steps SHALL show, under the agent's message, which step shows out of how many (`2 of 4`) and a label per step: the field's title, else its key, with a mark on each step whose field holds a value that breaks no rule. The labels SHALL NOT be controls. The header SHALL be read with the card's message by a screen reader.

#### Scenario: Labels and checks
- **WHEN** a question of fields `Editor`, `Shell` and `Theme` shows its third step, `Editor` was answered `Vim` and the optional `Shell` was left empty
- **THEN** the header reads `3 of 3`, `Editor` carries the answered mark, `Shell` carries none, and `Theme` is shown as the current step

#### Scenario: Labels aren't controls
- **WHEN** the user clicks the `Editor` label while the card shows its third step
- **THEN** the card still shows its third step
