## ADDED Requirements

### Requirement: Pending prompt input footer items
A footer item the owner gives as pending SHALL be drawn as a disabled control is, at half opacity with no hover, and a press on it SHALL ask the owner nothing. It SHALL keep its place among the other items, and SHALL NOT be a keyboard stop.

#### Scenario: A pending item
- **WHEN** the owner gives a footer item `plan` as pending, and the user presses it
- **THEN** the footer shows `plan` at half opacity, and the owner is asked nothing

#### Scenario: No longer pending
- **WHEN** the owner then gives the same item as not pending, and the user presses it
- **THEN** it is drawn as the other items are, and the owner is asked with its key

### Requirement: A disabled prompt input looks disabled
While its status is disabled, a prompt input SHALL draw its frame, its text area and its bottom row's controls at half opacity, with no caret and no hover, after shadcn's Input Group and Textarea. It SHALL show its reason and the reason's actions at full opacity, in the frame's top addon above the text. The bottom row SHALL NOT hold the reason, so the add button and the footer items keep their places whatever the status.

#### Scenario: Disabled with a reason
- **WHEN** the owner gives the status as disabled with the reason `choose a conversation first`
- **THEN** the text area and the bottom row are at half opacity with no caret, the reason is at full opacity above the text, and the add button sits where it does when the input is ready

#### Scenario: Ready again
- **WHEN** the status then becomes ready
- **THEN** the reason is gone, the frame is drawn at full opacity with the caret, and the add button hasn't moved
