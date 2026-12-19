# Spec Delta

## MODIFIED Requirements

### Requirement: Keyboard path through an agent zone
An agent zone SHALL be operable from the keyboard alone. Tab and shift-tab SHALL move focus among the prompt input, the queue row's buttons while it shows, the login row's method group and its `Log in` button, or its "Cancel login" button while a login runs, the buttons of pending permission rows, waiting question cards' controls, and the stop button while it shows, in that order and wrapping, and SHALL NOT leave the zone. Keyboard focus SHALL go to the prompt input when the zone is focused.

#### Scenario: Back to the prompt
- **WHEN** focus is on a permission row's last button and the user presses tab with no turn's stop button shown
- **THEN** focus is on the prompt input

#### Scenario: To the login row
- **WHEN** the login row shows two methods, nothing is queued, and focus is on the prompt input
- **THEN** tab puts focus on the group's first method, and tab again on `Log in`

#### Scenario: Into a question
- **WHEN** a question card with a single-select and a text field waits on its first step, nothing is queued, no permission waits, and focus is on the prompt input
- **THEN** tab puts focus on the step tabs, tab again on the single-select, then on `Next`, then on `Cancel`

#### Scenario: Out of a question
- **WHEN** focus is on `Cancel` of a question card's first step, no turn's stop button shows, and the user presses tab
- **THEN** focus is on the prompt input

### Requirement: Question cards
A waiting question SHALL be shown as a card in the conversation: the agent's message as its title, its fields one step at a time, and its `Cancel` and `Submit` buttons (see "A question is asked one field at a time"); a question of one field SHALL be its single step. When the question names a tool call, the card SHALL stand in that call's place and the call's line SHALL NOT be shown; otherwise the card SHALL come at the conversation's end.

#### Scenario: In its tool call's place
- **WHEN** the agent reports tool call `AskUserQuestion` and asks a question naming it
- **THEN** the conversation shows the question card where the call's line was, and no line for the call

#### Scenario: Naming no tool call
- **WHEN** the agent asks a question naming no tool call
- **THEN** the card ends the conversation

#### Scenario: One field
- **WHEN** the agent asks a question of one field `Name`
- **THEN** the card shows `Name`, then `Cancel` at the button row's start and `Submit` at its end, with no step tabs, no `N of M`, no `Review`, and no `Back` or `Next`

### Requirement: Field errors
A field whose value breaks its rules (a required field left empty, a number out of bounds or not a number, text too short, too long or not of its format, too few or too many choices) SHALL show the reason under it once the user has left the field, pressed `Next` on its step, or pressed `Submit`. `Next`, and `Submit` on a question of one field, SHALL hold the step and keep focus in the field while it breaks its rules, sending nothing; `Submit` SHALL NOT be disabled.

#### Scenario: Out of bounds
- **WHEN** a question's only field is an integer between 1 and 10, it holds `11`, and the user tabs out of it
- **THEN** the field shows an error saying the value must be at most 10, and `Submit` is enabled

#### Scenario: Required and empty
- **WHEN** a question's only field is required and empty
- **THEN** no error shows until the user leaves the field or presses `Submit`

#### Scenario: Submit on a one-field question that breaks its rules
- **WHEN** a question's only field `Name` is required and empty, and the user presses `Submit`
- **THEN** nothing is sent, `Name` shows an error saying it is required, and focus is in `Name`

#### Scenario: Next on a field that breaks its rules
- **WHEN** a question of three fields shows its first step, a required text field `Name` left empty, and the user presses `Next`
- **THEN** `Name` shows an error saying it is required, the card still shows `1 of 3`, and focus stays in `Name`

### Requirement: A focused question control is in view
When keyboard focus moves with tab or shift-tab onto a control of a question card that isn't wholly in view, the conversation SHALL scroll the least distance that shows the control's field. When a question control has focus and the user scrolls its card wholly out of view, focus SHALL go back to the prompt input and the question SHALL stay waiting, its typed values and its step kept.

#### Scenario: Tab to a question below the view
- **WHEN** the user has scrolled up, a question of three fields arrives below the view, and the user presses tab in the prompt input
- **THEN** the conversation scrolls to show the card's step tabs, focused on the first step's tab

#### Scenario: Scrolled away
- **WHEN** a question's text field holding `Ada` has focus and the user scrolls the card out of view with the wheel
- **THEN** the prompt input has focus, and the field still holds `Ada`

#### Scenario: Scrolled away on a later step
- **WHEN** a question of three fields shows `2 of 3`, a control of it has focus, and the user scrolls the card out of view and back
- **THEN** the card still shows `2 of 3`, and tab from the prompt input reaches its step tabs, then the second step's first control

### Requirement: A question's summary row
Once answered, a question SHALL collapse to one row in the place its card stood: the agent's message, then each field's title with the value given (option titles rather than values, a multi-select's titles joined with commas, text in full), or `Declined` when the user pressed `Cancel`, `Cancelled` when the turn was stopped or the request could no longer be answered, or `No longer needed` when the agent withdrew it. A question naming a tool call SHALL show the call's line again.

#### Scenario: Answered
- **WHEN** the user submits `Size` = `Large` and `Targets` = `Linux` and `macOS`
- **THEN** the row reads the message, `Size: Large` and `Targets: Linux, macOS`

#### Scenario: Declined
- **WHEN** a question waits and the user presses its `Cancel`
- **THEN** its card becomes the summary row reading `Declined`

#### Scenario: Withdrawn
- **WHEN** a question waits and the agent withdraws it
- **THEN** its card becomes the summary row reading `No longer needed`, with no countdown shown before

#### Scenario: Turn stopped
- **WHEN** a question waits and the user stops the turn
- **THEN** its card becomes the summary row reading `Cancelled`

#### Scenario: Replayed
- **WHEN** Brindle reopens a zone whose question was answered with a typed text
- **THEN** the summary row shows the typed text

## ADDED Requirements

### Requirement: Answering or declining a question
`Submit` SHALL send the card's values as the answer, leaving out optional fields left empty; it SHALL show only on the last step: the review step, or a one-field question's only step. `Cancel` SHALL decline the whole question from any step, the review step included; the agent carries on. Escape SHALL NOT answer (see "Escape in a question card"). `Back`, `Next`, the step tabs and the review rows SHALL only move between steps. The card SHALL offer no other way to answer.

#### Scenario: Submit
- **WHEN** a question asks `Name` and the user types `Ada` and presses `Submit`
- **THEN** the agent receives `accept` with `Name`'s value `Ada`, and the card collapses to its summary row

#### Scenario: Enter submits a one-field question
- **WHEN** a question's only field is `Name`, focus is in it holding `Ada`, and the user presses enter
- **THEN** the agent receives `accept` with `Name`'s value `Ada`

#### Scenario: Submit from the review step
- **WHEN** a question asks `Name`, `Editor` and `Confirm`, and the user types `Ada`, presses `Next`, picks `Vim`, presses `Next`, checks `Confirm`, presses `Next` and presses `Submit`
- **THEN** the agent receives one `accept` holding `Name` `Ada`, `Editor` `vim` and `Confirm` true

#### Scenario: Cancel on a middle step
- **WHEN** a question of three fields shows `2 of 3` and the user presses `Cancel`
- **THEN** the agent receives `decline`, and the summary row reads `Declined`

#### Scenario: Cancel on the review step
- **WHEN** a question of three fields shows its review step and the user presses `Cancel`
- **THEN** the agent receives `decline`, and the summary row reads `Declined`

#### Scenario: Cancel on a one-field question
- **WHEN** a question's only field `Name` holds `Ada` and the user presses `Cancel`
- **THEN** the agent receives `decline` with no values, and the summary row reads `Declined`

### Requirement: A question is asked one field at a time
A question card SHALL show one step at a time: a step per field in order, then, from two fields up, a last review step. Under a step SHALL be a button row: `Cancel` at its start; `Back` then `Next` at its end, or on the review step `Back` then `Submit`. A one-field question SHALL have that one step, with no step tabs and no `Back`, and `Submit` in `Next`'s place. A field's step SHALL show the step tabs and the field; the review step the step tabs and the review list.

#### Scenario: The first step
- **WHEN** the agent asks a question of fields `Name`, `Editor` and `Confirm`
- **THEN** the card shows the step tabs with `1 of 3`, the `Name` field alone, `Cancel` at the button row's start, and a disabled `Back` and `Next` at its end, with no `Submit`

#### Scenario: The last field's step
- **WHEN** the card of that question shows its third step
- **THEN** it shows `3 of 3`, the `Confirm` field alone, `Cancel`, and `Back` and `Next`, with no `Submit`

#### Scenario: The review step's buttons
- **WHEN** the card of that question shows its review step
- **THEN** it shows `Cancel` at the button row's start and `Back` and `Submit` at its end, with no `Next`

### Requirement: A question's step tabs
A card of two or more fields SHALL show a row of step tabs: one per field, labelled with the field's title, else `Question N` by its place, then `Review`. The current step's tab SHALL be active; a field holding a value that breaks no rule SHALL carry a check, and one showing its error an error mark. Beside the row SHALL be `N of M` on a field's step (fields only), or `K of M answered` on the review step.

#### Scenario: Labels and marks
- **WHEN** a question of fields `Editor`, `Shell` and `Theme` shows its third step, `Editor` was answered `Vim` and the optional `Shell` was left empty
- **THEN** the row reads `Editor`, `Shell`, `Theme`, `Review` with `3 of 3` beside it, `Editor` carries a check, `Shell` carries no mark, and `Theme` is the active tab

#### Scenario: A field with no title
- **WHEN** a question's second field has no title
- **THEN** its tab reads `Question 2`

#### Scenario: An error mark
- **WHEN** a required text field `Name` was left empty by moving to the second step's tab
- **THEN** `Name`'s tab carries the error mark

### Requirement: Moving between a question's steps
`Next`, or enter in a step's text input or on its choices, SHALL show and focus the next step when the step's field breaks no rule (an optional field left empty breaks none); from the last field it SHALL show the review step, and on a question of one field enter SHALL press `Submit`. While the field breaks its rules, `Next` SHALL show its error and keep the step and focus. `Back` SHALL show and focus the previous step, and be disabled on the first. Moving SHALL keep every value.

#### Scenario: Next
- **WHEN** a question's first step holds `Ada` in `Name` and the user presses `Next`
- **THEN** the card shows `2 of 3` and `Editor`, with focus on `Editor`'s first option

#### Scenario: Enter advances
- **WHEN** focus is in `Name` holding `Ada` on the first step and the user presses enter
- **THEN** the card shows `2 of 3`, and nothing is sent to the agent

#### Scenario: Enter on the last field
- **WHEN** focus is on the third and last field's choices, which hold a valid choice, and the user presses enter
- **THEN** the card shows its review step, focus is on its first row, and nothing is sent

#### Scenario: An optional field left empty
- **WHEN** a question's first step is an optional text field left empty and the user presses `Next`
- **THEN** the card shows its second step, and no error shows

#### Scenario: Back keeps the answers
- **WHEN** the user typed `Ada` in `Name`, pressed `Next`, picked `Vim`, and presses `Back`
- **THEN** the card shows `1 of 3` with `Name` holding `Ada` and focused, and `Next` shows `Editor` with `Vim` still picked

### Requirement: Jumping to a question's step
A press on a step tab, ctrl-pagedown or ctrl-pageup with focus anywhere in the card, and the step tabs' own keys SHALL show the chosen step without checking the field left, which SHALL then show its error if it breaks its rules. Ctrl-pagedown and ctrl-pageup SHALL show the following and previous step, wrapping. While focus is in the card these keys SHALL NOT switch the window's tabs; ctrl-tab still SHALL.

#### Scenario: Past an invalid field
- **WHEN** the first step's required `Name` is empty and the user clicks the `Review` tab
- **THEN** the card shows the review step, and `Name`'s tab carries the error mark

#### Scenario: Ctrl-pagedown from a field
- **WHEN** focus is in `Name` on the first step and the user presses ctrl-pagedown
- **THEN** the card shows `2 of 3`, focus is on `Editor`'s first option, and the window's tab is unchanged

#### Scenario: Ctrl-pageup wraps
- **WHEN** the card shows its first step, focus is in it, and the user presses ctrl-pageup
- **THEN** the card shows its review step

### Requirement: A question's review step
The review step SHALL list every field in order with its title and answer as a person reads it: a choice's title, `No answer` for an optional field left empty, or the error of a field that breaks its rules. Each row SHALL be one control; its press or enter SHALL show that field's step and focus its field. `Submit` SHALL never be disabled; while any field breaks its rules it SHALL send nothing and focus the first such field's row.

#### Scenario: The answers
- **WHEN** `Name` holds `Ada`, `Editor` has `Vim` picked, the optional `Shell` is empty, and the card shows its review step
- **THEN** the rows read `Name` `Ada`, `Editor` `Vim` and `Shell` `No answer`

#### Scenario: A row jumps to its field
- **WHEN** focus is on the review step's `Editor` row and the user presses enter
- **THEN** the card shows `2 of 3`, focus is on `Editor`'s chosen option, and nothing is sent

#### Scenario: Submit with an invalid field
- **WHEN** the review step shows the required `Name` empty and the user presses `Submit`
- **THEN** nothing is sent, `Name`'s row shows that it is required, and focus is on `Name`'s row

### Requirement: Keys in a question's step tabs
The step tabs SHALL be one tab stop, focus resting on the active tab. Left and right SHALL show the previous and next step, wrapping, and home and end the first and last, with focus kept on the tabs (automatic activation). Enter or space on a tab SHALL move focus to that step's first control, or the review step's first row.

#### Scenario: Arrows show steps
- **WHEN** focus is on the first step's tab and the user presses right
- **THEN** the card shows `2 of 3`, and focus is on the `Editor` tab

#### Scenario: End to the review step
- **WHEN** focus is on the step tabs and the user presses end
- **THEN** the card shows its review step, and focus is on the `Review` tab

#### Scenario: Enter goes into the step
- **WHEN** focus is on the `Editor` tab and the user presses enter
- **THEN** focus is on `Editor`'s first option, and the card still shows `2 of 3`

### Requirement: Keys in a question's choices
While focus is on a select's options (not its `Other` row's input or its note box): up and down SHALL move between the options, choosing in a single-select; space SHALL choose or toggle the focused option; 1 to 9 SHALL choose (single-select) or toggle (multi-select) the Nth option, the `Other` row counted last. A digit choosing `Other` SHALL focus its input. Choosing SHALL NOT move to another step.

#### Scenario: A number chooses
- **WHEN** focus is on the options `Neovim`, `Vim` and `Emacs` of a single-select and the user presses 2
- **THEN** `Vim` is chosen, and the card still shows the same step

#### Scenario: A number toggles
- **WHEN** focus is on a multi-select's first checkbox of `Linux`, `Windows` and `macOS` and the user presses 3
- **THEN** `macOS` is checked and focused

#### Scenario: Digits in Other's input are text
- **WHEN** focus is in a single-select's `Other` input and the user types 2
- **THEN** the input holds `2`, and the chosen row is still `Other`

#### Scenario: Down moves between checkboxes
- **WHEN** focus is on a multi-select's first checkbox and the user presses down
- **THEN** focus is on its second checkbox, and nothing is toggled

### Requirement: Escape in a question card
Escape while focus is inside a question card SHALL move focus to the prompt input and SHALL NOT answer: the question SHALL stay waiting with its values and its step. While an input method composes in the card, escape SHALL only cancel the composition. Only `Cancel` SHALL decline a question.

#### Scenario: Escape leaves the card
- **WHEN** focus is on a question card's field holding `Ada` on its second step and the user presses escape
- **THEN** focus is on the prompt input, nothing is sent to the agent, and the card still shows `2 of 3` with `Ada` kept

#### Scenario: Escape on a one-field card
- **WHEN** focus is in a one-field card's `Name` and the user presses escape
- **THEN** focus is on the prompt input, and the question still waits

### Requirement: Focus in a question with steps
A step change by `Next`, `Back`, ctrl-pagedown, ctrl-pageup, enter or space on a tab, a press on a tab, or a review row SHALL focus the new step's first control: a text input, a checkbox, or a select's chosen option (else its first); on the review step, its first row. Tab SHALL move through the step tabs, the shown step's controls (or the review rows), `Back` while enabled, `Next` or `Submit`, then `Cancel`, and on out of the card; shift-tab the reverse.

#### Scenario: A pointer jump focuses the field
- **WHEN** the user clicks the `Confirm` tab
- **THEN** the card shows `3 of 3`, and focus is on `Confirm`'s checkbox

#### Scenario: Tab stays in the step
- **WHEN** the card shows its first step and focus is on `Name`
- **THEN** tab moves focus to `Next`, then `Cancel`, and never to `Editor` or `Confirm`

#### Scenario: Through the review step
- **WHEN** the card shows its review step of three fields and focus is on the step tabs
- **THEN** tab moves focus to the three rows in order, then `Back`, `Submit` and `Cancel`

#### Scenario: Through a one-field card
- **WHEN** a one-field card waits and focus is in its field
- **THEN** tab moves focus to `Submit`, then `Cancel`, then out of the card

### Requirement: A question with steps for a screen reader
The step tabs SHALL be a tab list named `Questions`, each tab a tab named by its label, selected when active, in its place in the set, and described by its mark in words. The shown step SHALL be a tab panel named by its tab's label and described by its `N of M` text. The review step's rows SHALL be a list, each item a button named by its title and answer.

#### Scenario: The tree of a step
- **WHEN** a question of three fields shows its second step, `Name` answered
- **THEN** the tree holds a tab list `Questions` of four tabs, `Name` described `answered`, `Editor` selected, and a tab panel `Editor` described `2 of 3`

#### Scenario: The tree of the review step
- **WHEN** the card shows its review step and `Name` holds `Ada`
- **THEN** the tree holds a list whose first item is a button named `Name: Ada`

## REMOVED Requirements

### Requirement: Submitting and skipping a question
**Reason**: Escape no longer skips a question (the user's decision of 2026-12-18: nothing declines silently), and a card submits only from its last step (the review step, or a one-field card's only step). Replaced by "Answering or declining a question" and "Escape in a question card"; the card's `Skip` is now `Cancel` (the user's decision of 2026-12-18).
**Migration**: Press `Cancel` to decline a question; escape now moves focus to the prompt input and leaves the question waiting.
