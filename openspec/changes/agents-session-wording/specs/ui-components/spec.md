# Spec Delta

## MODIFIED Requirements

### Requirement: Prompt input reason action
Given a reason, a prompt input SHALL show it as text at the start of its bottom addon, wrapping at the addon's width, and given action labels, a small outline button for each after it. Each button SHALL be a keyboard stop right after the textarea and SHALL ask the owner when pressed; it SHALL never change the textarea's text. Without a label, no button SHALL show and it SHALL be no stop.

#### Scenario: Action after the reason
- **WHEN** the owner gives a disabled prompt input the reason `the agent has exited` and the action `Continue session`, and the user presses Tab in the textarea, then enter
- **THEN** the button has focus after the Tab, the enter asks the owner for the action, and the textarea's text is unchanged

#### Scenario: Action taken away
- **WHEN** the owner takes the action away
- **THEN** no button shows after the reason, and Tab from the textarea doesn't reach one

### Requirement: Empty states
An empty state SHALL show, centred in its area, an optional media icon, a title, an optional description and the owner's content (its buttons) under them.

#### Scenario: Title and buttons
- **WHEN** an empty state titled `Choose a session` holds two buttons
- **THEN** the title shows above its description, and the buttons under both

### Requirement: A disabled prompt input looks disabled
While its status is disabled, a prompt input SHALL draw its frame, its text area and its bottom row's controls at half opacity, with no caret and no hover, after shadcn's Input Group and Textarea. It SHALL show its reason and the reason's actions at full opacity, in the frame's top addon above the text. The bottom row SHALL NOT hold the reason, so the add button and the footer items keep their places whatever the status.

#### Scenario: Disabled with a reason
- **WHEN** the owner gives the status as disabled with the reason `choose a session first`
- **THEN** the text area and the bottom row are at half opacity with no caret, the reason is at full opacity above the text, and the add button sits where it does when the input is ready

#### Scenario: Ready again
- **WHEN** the status then becomes ready
- **THEN** the reason is gone, the frame is drawn at full opacity with the caret, and the add button hasn't moved

### Requirement: Alert actions
An alert SHALL be able to hold actions the owner gives, drawn as small outline buttons in its action slot, in the owner's order. Each SHALL be a keyboard stop through the focus handle the owner passes, activated by enter, space or a primary press, and SHALL ask the owner for its action by key. An alert with no actions SHALL take no focus, as before.

#### Scenario: Two actions
- **WHEN** an alert is given the actions `Retry` and `New session`
- **THEN** it shows two outline small buttons reading `Retry` and `New session`, in that order

#### Scenario: A press asks the owner
- **WHEN** the user presses `Retry`
- **THEN** the owner is asked for the `Retry` action, and the alert changes nothing itself
