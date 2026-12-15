## ADDED Requirements

### Requirement: Agent zone text names
An agent zone's selectable texts (a paragraph, a heading, a list item's text, a quote's text, a table cell, a code block's code) SHALL be named `text:N.P.K`, N and P as the `--- block` lines number entries and parts, and K from 0 in reading order within the part. A thought's texts SHALL be numbered as part 0 of its entry, and a user message's part P's text as `text:N.P.0`.

#### Scenario: Selecting a paragraph by its name
- **WHEN** agent message 2's first part is the paragraph `Hello there`, and Brindle runs with `--press @text:2.0.0+0,0.5 --release @text:2.0.0+1,0.5 --dump-screen-after 3`
- **THEN** the dump has `--- agent-selection from=2.0.0:0 to=2.0.0:11 "Hello there"`

### Requirement: The conversation's selection in the dump
While text is selected in an agent zone's conversation, its dump SHALL print, after the entry lines, `--- agent-selection from=N.P.K:B to=N.P.K:B[ dragging] "TEXT"`: the selection's start and end in reading order, each as the text's name `N.P.K` (as `text:N.P.K` numbers it) and a byte offset B in that text, ` dragging` while the drag is held, and TEXT what `Copy` would give, escaped onto one line. With nothing selected it SHALL print no such line. `--wait-for` SHALL match it.

#### Scenario: A selection across two messages
- **WHEN** entry 1 is the user's message `hello`, entry 2 the agent's `Hi there`, and the user has dragged from before `hello` to after `Hi`
- **THEN** the dump has `--- agent-selection from=1.0.0:0 to=2.0.0:2 "hello\n\nHi"`

#### Scenario: No selection
- **WHEN** nothing is selected in the conversation and the dump is taken
- **THEN** the dump has no `--- agent-selection` line

### Requirement: Triple-click debug step
Brindle SHALL support a repeatable `--triple-click <POS>` step that presses and releases the left button three times at POS, with click counts of 1, 2 and 3, as a real triple-click arrives. `POS` SHALL take either form, and the step SHALL be delivered as the other pointer steps are.

#### Scenario: Triple-clicking a code line
- **WHEN** agent message 2's first part is a code block of the lines `let a = 1;` and `let b = 2;`, and Brindle runs with `--triple-click @text:2.0.0+0.1,0.75 --dump-screen-after 3`
- **THEN** the dump's `--- agent-selection` line's text is `let b = 2;`
