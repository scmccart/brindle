# Spec Delta

## ADDED Requirements

### Requirement: Chain of thought
A chain of thought SHALL be a collapsible trace line summarising steps, with the steps below it, indented after a border line, as a trace line's open content. Its summary line SHALL take the owner's title, description, status and open state; while running it SHALL show a spinner in place of its icon. A press on it SHALL ask the owner to flip it. It SHALL take no focus.

#### Scenario: Running
- **WHEN** a chain of thought titled `Working…` is running and open with two steps
- **THEN** its title shimmers beside a spinner, and both steps show below it, indented after one border line

#### Scenario: Closed
- **WHEN** its owner closes it
- **THEN** only its summary line shows, its chevron turned back

### Requirement: Steps drawn as list items
A chain of thought's steps SHALL be drawable one per item of a message scroller, each on its own inset, so that consecutive insets join into one border line from the first step to the last.

#### Scenario: Three steps as list items
- **WHEN** three steps are drawn on their own insets as consecutive items of a message scroller
- **THEN** their border lines meet, reading as one line from the first step to the last

### Requirement: A trace line's trailing parts
A trace line's description and trailing icon SHALL follow its title at the line's gap, not the line's far end: the line SHALL be as wide as its parts, up to its row's width, and only its title SHALL be cut when the row is narrower.

#### Scenario: A short title in a wide row
- **WHEN** a trace line titled `Read main.rs` with the description `+12 −3` is drawn in a row 1000 pixels wide
- **THEN** the description starts the line's gap after the title's end, far from the row's end

### Requirement: Tool rows revealed on hover
When its owner asks a tool row to reveal on hover, its summary and `chevron-right` SHALL show only while the pointer is over the row or the owner marks it shown, and always when its status is error. They SHALL keep their room while hidden, so the title is cut the same.

#### Scenario: Revealed on hover
- **WHEN** a tool row that reveals on hover, with the summary `+12 −3` and a sheet to open, has the pointer moved onto it and then away
- **THEN** the summary and `chevron-right` show while the pointer is over it and are hidden after, and the title's bounds don't change

#### Scenario: A failed row
- **WHEN** a tool row that reveals on hover has the error status and the summary `exit 1`
- **THEN** `exit 1` shows with the pointer away from it

#### Scenario: Marked shown
- **WHEN** the owner marks a tool row that reveals on hover as shown
- **THEN** its summary shows with the pointer away from it

### Requirement: A message scroller reset to its start
An owner SHALL be able to reset a message scroller to its start: its first item's top at the view's top, scrolled away from its end (showing the scroll button) unless all its items fit, so items that grow or are added don't move the items in view until it is scrolled to its end.

#### Scenario: Reset to its start
- **WHEN** the owner resets a message scroller to its start with items three views tall, and then the last item grows
- **THEN** the first item's top is at the view's top, the scroll button shows, and the items in view don't move

#### Scenario: Scrolled to the end, it follows
- **WHEN** the user then presses the scroll button and the last item grows
- **THEN** the end of that item is in view
