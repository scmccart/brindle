# Spec Delta

## MODIFIED Requirements

### Requirement: The prompt input
An agent zone SHALL have a multi-line prompt input under the conversation, taking typing from the moment the zone opens. Enter SHALL send its text except on a list item (see "Continuing a list in the prompt input"), ctrl-enter SHALL always send it, and shift-enter SHALL add a line. A sent prompt SHALL leave the input empty once the server accepts it; a refused one SHALL stay in the input, with the reason shown beside it. Blank text SHALL NOT be sent.

#### Scenario: Send
- **WHEN** the agent is ready, the user types `hi` and presses enter
- **THEN** the input is empty, and the conversation shows the user message `hi`

#### Scenario: Two lines
- **WHEN** the user types `one`, presses shift-enter, types `two` and presses enter
- **THEN** the conversation shows one user message of two lines, `one` and `two`

#### Scenario: Refused prompt
- **WHEN** the user sends a prompt the server refuses
- **THEN** the text stays in the input, and the reason is shown beside it

#### Scenario: Enter as an attached zone shows ready
- **WHEN** an attached zone's replay shows the agent ready before Brindle has finished setting up the session, and the user types `hi` and presses enter
- **THEN** `hi` stays in the input as on its way with no reason shown, and once the session is set up `hi` is sent without another enter, the input is empty, and the agent receives it once

#### Scenario: Ctrl-enter on a list item
- **WHEN** the input holds `Steps:\n- build\n- test` with the cursor after `test`, and the user presses ctrl-enter
- **THEN** the agent receives `Steps:\n- build\n- test`, and the input is empty

## ADDED Requirements

### Requirement: Enter before the session is set up
Enter before the zone's session is set up SHALL keep the text in the input, as on its way with no reason shown, and SHALL send it once the session is set up, with no second enter.

#### Scenario: Enter while a new zone sets up its session
- **WHEN** a new agent zone's session isn't set up yet, and the user types `hi` and presses enter
- **THEN** `hi` stays in the input as on its way with no reason shown, and once the session is set up it is sent without another enter


### Requirement: Continuing a list in the prompt input
Enter on a list item of the prompt input that holds text SHALL insert a line break, the item's indentation and the next marker: the same bullet, the next number with the same delimiter, or the same marker with an unchecked box for a task item; text after the cursor SHALL move to the new item. A list item is a line of `-`, `*` or `+`, or a number and `.` or `)`, then a space, after leading spaces, outside a fenced code block.

#### Scenario: A bullet
- **WHEN** the input holds `- milk` with the cursor at its end and the user presses enter
- **THEN** the input holds `- milk\n- ` with the cursor at its end, and nothing is sent

#### Scenario: A number
- **WHEN** the input holds `1) build` with the cursor at its end and the user presses enter
- **THEN** the input holds `1) build\n2) `

#### Scenario: A done task
- **WHEN** the input holds `- [x] build` with the cursor at its end and the user presses enter
- **THEN** the input holds `- [x] build\n- [ ] `

#### Scenario: Splitting an item
- **WHEN** the input holds `- milk eggs` with the cursor before `eggs` and the user presses enter
- **THEN** the input holds `- milk \n- eggs` with the cursor before `eggs`

#### Scenario: In a code block
- **WHEN** the input holds a fenced code block whose last line is `- not a list`, the cursor at that line's end, and the user presses enter
- **THEN** the prompt is sent

### Requirement: Enter on the largest list number
Enter on a numbered list item of the prompt input whose number is the largest an item holds (999999999) SHALL insert a plain line break, with no marker, and SHALL send nothing.

#### Scenario: Past the largest number
- **WHEN** the input holds `999999999. a` with the cursor at its end and the user presses enter
- **THEN** the input holds `999999999. a\n` with the cursor at its end, and nothing is sent

### Requirement: Enter inside a list item's marker
Enter on a list item of the prompt input with the cursor in its marker or its indentation, before the item's text, SHALL insert a blank line above the item, moving the item down, with the cursor where it was in the item. It SHALL add no marker and send nothing.

#### Scenario: In the marker
- **WHEN** the input holds `x\n- a` with the cursor between `-` and the space, and the user presses enter
- **THEN** the input holds `x\n\n- a` with the cursor between `-` and the space, and nothing is sent

#### Scenario: In the indentation
- **WHEN** the input holds `x\n  - a` with the cursor in the two leading spaces, and the user presses enter
- **THEN** the input holds `x\n\n  - a`, and nothing is sent

### Requirement: Ending a list in the prompt input
Enter on a list item of the prompt input that holds no text (its marker alone, or its marker and box alone) SHALL remove the marker and its indentation, leaving the line empty with the cursor on it, and SHALL send nothing. Enter on a line that isn't a list item SHALL send, as it does with no list.

#### Scenario: An empty item
- **WHEN** the input holds `- milk\n- ` with the cursor at its end and the user presses enter
- **THEN** the input holds `- milk\n` with the cursor at its end, and nothing is sent

#### Scenario: Then sending
- **WHEN** the input holds `- milk\n` with the cursor at its end and the user presses enter
- **THEN** the prompt is sent

#### Scenario: A nested empty item
- **WHEN** the input holds `- a\n  - ` with the cursor at its end and the user presses enter
- **THEN** the input holds `- a\n` with the cursor at its end

### Requirement: Indenting list items in the prompt input
Tab on a list item of the prompt input SHALL nest it under the item above it at its level, indenting it to the column where that item's text starts; with a selection, each list item it touches SHALL nest. Tab on a list's first item SHALL change nothing. Shift-tab on a nested item SHALL outdent it to its parent's indentation. Tab on a line that isn't a list item, and shift-tab on an item that isn't nested, SHALL move focus as they do elsewhere.

#### Scenario: Nesting a bullet
- **WHEN** the input holds `- a\n- b` with the cursor in `b` and the user presses tab
- **THEN** the input holds `- a\n  - b`, and focus stays in the input

#### Scenario: Outdenting
- **WHEN** the input holds `- a\n  - b` with the cursor in `b` and the user presses shift-tab
- **THEN** the input holds `- a\n- b`

#### Scenario: Shift-tab leaves from the top level
- **WHEN** the input holds `- a` with the cursor in it and the user presses shift-tab
- **THEN** focus moves to the zone's previous keyboard stop, and the text is unchanged

#### Scenario: Tab leaves from a line that isn't an item
- **WHEN** the input holds `fix the build` and the user presses tab
- **THEN** focus moves to the zone's next keyboard stop

### Requirement: Nested lines move with a tabbed item
Tab on a list item of the prompt input SHALL move the lines nested under it, the deeper-indented lines that follow it up to the next line at its depth or shallower, by as many columns as the item, so they stay its children. Shift-tab SHALL leave them where they are.

#### Scenario: Nesting an item with its children
- **WHEN** the input holds `1. a\n2. b\n   1. x\n3. c` with the cursor in `b` and the user presses tab
- **THEN** the input holds `1. a\n   1. b\n      1. x\n2. c`, and `x` is still `b`'s child

#### Scenario: Outdenting leaves the children
- **WHEN** the input holds `- a\n  - b\n    - c` with the cursor in `b` and the user presses shift-tab
- **THEN** the input holds `- a\n- b\n    - c`

### Requirement: Numbering lists in the prompt input
After enter, tab or shift-tab changes a list in the prompt input, each numbered list the change touched SHALL be numbered from its first item's number, up by one per item at its level. A nested numbered list SHALL start at 1. Typing or deleting text SHALL renumber nothing.

#### Scenario: An item inserted
- **WHEN** the input holds `1. a\n2. b` with the cursor after `a` and the user presses enter
- **THEN** the input holds `1. a\n2. \n3. b`

#### Scenario: An item nested
- **WHEN** the input holds `1. a\n2. b\n3. c` with the cursor in `b` and the user presses tab
- **THEN** the input holds `1. a\n   1. b\n2. c`

#### Scenario: A list starting at 3
- **WHEN** the input holds `3. a` with the cursor at its end and the user presses enter
- **THEN** the input holds `3. a\n4. `

#### Scenario: The items left behind by an outdent
- **WHEN** the input holds `1. a\n   1. x\n   2. y\n   3. z` with the cursor in `y` and the user presses shift-tab
- **THEN** the input holds `1. a\n   1. x\n2. y\n   1. z`

### Requirement: Keys the prompt's list editing leaves alone
While an input method composes, or a `/` command or `@` mention list shows, enter, tab and shift-tab in the prompt input SHALL do what they do with no list. Pasted text SHALL NOT be changed. Shift-enter SHALL insert a plain line break on a list item.

#### Scenario: Composing in a list item
- **WHEN** the input holds `- caf` and an input method is composing `é`, and the user presses enter
- **THEN** the composition is committed, the input holds `- café`, and no marker is inserted

#### Scenario: A command list
- **WHEN** the input holds `/mo` with the command list showing and the user presses enter or tab
- **THEN** the highlighted command replaces `/mo`, no marker is inserted, and focus stays in the input

#### Scenario: Ctrl-enter with a command list showing
- **WHEN** the input holds `/mo` with the command list showing and the user presses ctrl-enter
- **THEN** `/mo` is sent as typed, and the list closes

#### Scenario: Shift-enter in an item
- **WHEN** the input holds `- milk` with the cursor at its end and the user presses shift-enter
- **THEN** the input holds `- milk\n`
