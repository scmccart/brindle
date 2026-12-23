# Spec Delta

## ADDED Requirements

### Requirement: Prompt input ghost text
As a Brindle addition, a prompt input SHALL take a predicted text from its owner and show it, in place of its placeholder, while it is editable and holds no text, no composition, and no attachment: faded as the placeholder is, on one line, each run of white space a space, ending in an ellipsis when it doesn't fit, followed by a `Kbd` `Tab`. The textarea SHALL be described by the prediction and its key, and SHALL never hold, copy, or submit it before it is filled in.

#### Scenario: Shown
- **WHEN** the owner gives an empty prompt input the prediction `Run the tests\nthen commit`
- **THEN** the input shows `Run the tests then commit` faded, with a `Tab` hint, and its text is empty

#### Scenario: Hidden by what the input holds
- **WHEN** the user types a character, composes with an input method, or attaches a file
- **THEN** the prediction isn't shown, tab doesn't fill it in, and it shows again once the input is empty

### Requirement: Filling in the ghost text
Tab in a prompt input that shows ghost text SHALL fill the textarea with the whole prediction as one edit, its line breaks kept and its control and bidirectional-reordering characters left out, with the cursor at its end, and SHALL ask the owner nothing. Enter and shift-tab SHALL do what they do on an empty input.

#### Scenario: Filled
- **WHEN** a prompt input shows the prediction `Run the tests\nthen commit` and the user presses tab
- **THEN** its text is `Run the tests\nthen commit`, and the owner is asked nothing

#### Scenario: A second tab
- **WHEN** the prediction shows and the user presses tab twice
- **THEN** the first fills the input, and the second moves focus to the next keyboard stop

### Requirement: Prompt input text on its way
As a Brindle addition, a queue row whose owner offers it SHALL have a small outline `Send now` button before its remove button, with the owner's words for what it does as its tooltip and in its name. A text on its way SHALL be described as `Sending…`, with a remove button only when the owner allows it. A kept text the owner can't call unsent SHALL be described by the owner's words alone, with send-again and discard buttons.

#### Scenario: Send now offered
- **WHEN** the owner offers to send the queued text `next` now, with the words `Stop the turn, then send`
- **THEN** a `Send now` button with that tooltip is before the remove button, and pressing it asks the owner to send it now

#### Scenario: On its way
- **WHEN** the owner gives the text `next` as on its way, with no removal allowed
- **THEN** the item shows `next` and `Sending…`, and has no button

#### Scenario: Kept, perhaps sent
- **WHEN** the owner gives the text `next` as one that may have been sent, with the words `the agent may have received it`
- **THEN** the item shows `next` and `the agent may have received it`, without `not sent`, and send-again and discard buttons

## MODIFIED Requirements

### Requirement: Prompt input queue row
Given a queued text, a prompt input SHALL show it above its input group as a small muted item: the text as its title; `queued`, `not sent` and the owner's reason, or a description of "Prompt input text on its way" as its description; then its actions as small ghost icon buttons with tooltips: remove while waiting, send again and discard once not sent. Each button SHALL be a keyboard stop and SHALL ask the owner; the row SHALL never change the textarea's text.

#### Scenario: Queued row
- **WHEN** the owner gives a prompt input queued text `next`
- **THEN** an item above the input group shows `next` and `queued` with a remove button, and pressing the button asks the owner to remove it

#### Scenario: Held row
- **WHEN** the owner gives a prompt input the text `next` as not sent, with the reason `the turn was stopped`
- **THEN** the item shows `next`, `not sent · the turn was stopped`, and send-again and discard buttons, each asking the owner, and the textarea's text is unchanged
