# Spec Delta

## ADDED Requirements

### Requirement: Alert actions
An alert SHALL be able to hold actions the owner gives, drawn as small outline buttons in its action slot, in the owner's order. Each SHALL be a keyboard stop through the focus handle the owner passes, activated by enter, space or a primary press, and SHALL ask the owner for its action by key. An alert with no actions SHALL take no focus, as before.

#### Scenario: Two actions
- **WHEN** an alert is given the actions `Retry` and `New conversation`
- **THEN** it shows two outline small buttons reading `Retry` and `New conversation`, in that order

#### Scenario: A press asks the owner
- **WHEN** the user presses `Retry`
- **THEN** the owner is asked for the `Retry` action, and the alert changes nothing itself

### Requirement: Suggestion buttons
A suggestion row SHALL hold the owner's suggestions as small outline buttons in a row, each reading its suggestion on one line, each run of line breaks a space, the row scrolling sideways when they don't fit. Each SHALL be a keyboard stop through the focus handle the owner passes, activated by enter, space or a primary press, and SHALL ask the owner with its suggestion, changing nothing itself.

#### Scenario: A suggestion
- **WHEN** the owner gives the suggestion `Run the tests`
- **THEN** the row shows one small outline button reading `Run the tests`

#### Scenario: Pressed from the keyboard
- **WHEN** the button has focus and the user presses enter
- **THEN** the owner is asked with `Run the tests`

### Requirement: A menu item's mark
A menu item SHALL be able to show a short mark the owner gives, muted, at the item's end where a shortcut goes, in a shortcut's look. A mark SHALL NOT change what choosing the item does.

#### Scenario: A marked item
- **WHEN** a menu's item `Medium` has the mark `Recommended`
- **THEN** the item reads `Medium` and, at its end, a muted `Recommended`

### Requirement: A footer item's destructive value
A footer item with choices SHALL be able to draw its value in the destructive colour when its owner says so, its label staying muted and its chevron in the button's colour.

#### Scenario: Destructive value
- **WHEN** the owner gives a footer item `Mode` with the value `Bypass Permissions` and the destructive tone
- **THEN** the button reads `Mode` muted and `Bypass Permissions` in the destructive colour

### Requirement: Prompt input suggestion groups
A prompt input's suggestion list SHALL be able to hold groups, each under a muted heading the owner names, as a command list's groups are. The highlight SHALL move across groups as across one list.

#### Scenario: Two groups
- **WHEN** the owner gives two groups, `Commands` with one row and `Skills` with two, highlighting the second row overall
- **THEN** the list shows `Commands` above its row and `Skills` above its two, the first skill row highlighted
