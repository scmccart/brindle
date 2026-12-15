## ADDED Requirements

### Requirement: Copying a selection in the conversation
While text in an agent zone's conversation is selected, the `Copy` action SHALL copy the selected text to the clipboard; with nothing selected in the conversation it SHALL leave the clipboard alone. `ctrl-c`, `ctrl-shift-c` and `ctrl-insert` SHALL run `Copy` in an agent zone when the prompt input has no selection of its own, and the command palette SHALL list `Copy` in an agent zone. The message copy buttons and `copy_last_agent_message` SHALL keep copying Markdown source.

#### Scenario: Copy a selection with ctrl-c
- **WHEN** the user has selected `cargo test` in the agent message `Run **cargo test** first`, the prompt input has focus and no selection, and the user presses ctrl-c
- **THEN** the clipboard holds `cargo test`

#### Scenario: The prompt's selection wins its own key
- **WHEN** the user selects `draft` in the prompt input and presses ctrl-c
- **THEN** the clipboard holds `draft`

#### Scenario: Copy with nothing selected
- **WHEN** the clipboard holds `before`, nothing is selected in the conversation or the prompt input, and the user runs `Copy` from the command palette in an agent zone
- **THEN** the clipboard still holds `before`

### Requirement: Selecting text in the conversation
In an agent zone, the text of user messages, of agent messages (paragraphs, headings, list items, quotes, table cells and code blocks) and of open thoughts SHALL be selectable with the pointer: a press and drag selects from the press to the pointer, across texts, parts, messages and thoughts in reading order. The selection SHALL be drawn under the text it covers, row by row, in the zone's colours. Tool call lines, permissions, notices, failures, markers and the plan SHALL NOT be selectable.

#### Scenario: Drag over part of a paragraph
- **WHEN** an agent message reads `Run cargo test first` and the user presses before `cargo`, drags to after `test` and releases
- **THEN** `cargo test` is drawn selected, and `Copy` puts `cargo test` on the clipboard

#### Scenario: Across two messages
- **WHEN** the user message `hello` is followed by the agent message `Hi there`, and the user drags from before `hello` to after `Hi`
- **THEN** `Copy` puts `hello`, a blank line, and `Hi` on the clipboard

#### Scenario: A closed thought
- **WHEN** a thought is closed and the user drags across it from the message above to the message below
- **THEN** `Copy` gives the two messages' text and nothing of the thought

### Requirement: Selection gestures in the conversation
A double-click SHALL select the word under the pointer, and a triple-click the line under it (the text between hard line breaks); a drag after either SHALL extend by words or lines. A shift-press SHALL extend a selection to the pointer. A press in the zone that starts no selection SHALL clear it. A plain press on a link SHALL start a selection; a ctrl-click on a link SHALL act on it as before.

#### Scenario: Double-click a word
- **WHEN** the user double-clicks `cargo` in the agent message `Run cargo test first`
- **THEN** `cargo` is selected

#### Scenario: Triple-click a code line
- **WHEN** an agent message holds a code block of the lines `let a = 1;` and `let b = 2;`, and the user triple-clicks `b`
- **THEN** `let b = 2;` is selected and nothing of the first line

#### Scenario: Shift extends
- **WHEN** the user has selected `cargo` in `Run cargo test first` and shift-presses after `test`
- **THEN** `cargo test` is selected

#### Scenario: A press elsewhere clears
- **WHEN** text is selected in the conversation and the user presses on the space between two messages
- **THEN** nothing is selected in the conversation

#### Scenario: A drag over a link
- **WHEN** an agent message reads `see [docs](https://example.com) now`, and the user presses on `docs` without ctrl, drags to after `now` and releases
- **THEN** `docs now` is selected and no link is opened or confirmed

### Requirement: Focus and one selection in an agent zone
Keyboard focus SHALL stay in the prompt input through a press, a drag and a release on conversation text, and typed text SHALL go into the prompt input while a selection shows. Starting a selection in the conversation SHALL clear the prompt input's selection, keeping its cursor, and selecting text in the prompt input SHALL clear the conversation's selection.

#### Scenario: Focus stays in the prompt
- **WHEN** the prompt input has focus, the user drags over a message's text, releases, and types `x`
- **THEN** the prompt input still has focus and holds `x`

#### Scenario: One selection in the zone
- **WHEN** the prompt input holds `draft` with `draft` selected, and the user drags over a message's text
- **THEN** nothing is selected in the prompt input, and ctrl-c copies the message's selected text

### Requirement: What a copy of a conversation selection gives
A copy of a conversation selection SHALL give the text as shown: the selected part of each text; a tab between a table row's cells and a line break between its rows; a line break between list items, each item covered from its start preceded by its marker as shown (`•`, its number and `.`, or `[ ]` and `[x]` for a task); a code block's text as it is; and a blank line between other blocks and between messages. Items that aren't selectable SHALL add nothing.

#### Scenario: A list keeps its markers
- **WHEN** an agent message is a bulleted list of `one` and `two`, and the user drags from before `one` to after `two`
- **THEN** `Copy` puts `• one`, a line break, and `• two` on the clipboard

#### Scenario: A tool line in between copies nothing
- **WHEN** the agent message `First` is followed by a tool call line `Read file` and the agent message `Second`, and the user drags from before `First` to after `Second`
- **THEN** `Copy` puts `First`, a blank line, and `Second` on the clipboard, without `Read file`

#### Scenario: A table row
- **WHEN** an agent message's table has the row `a | b` and the user drags from before `a` to after `b`
- **THEN** `Copy` puts `a`, a tab, and `b` on the clipboard

### Requirement: A selection while the conversation changes
A conversation selection SHALL be kept by the messages it covers, not by their place on screen: it SHALL survive scrolling, text scrolled out of view SHALL still be copied, and text appended to a message SHALL leave it where it is. When a selected message's text is replaced by shorter text, the selection SHALL end at its new end.

#### Scenario: A streaming reply keeps the selection
- **WHEN** the user has selected `Hello` in an agent message that is still streaming, and ` world` is appended to it
- **THEN** `Hello` is still selected

#### Scenario: Scrolled out of view
- **WHEN** the user selects from the first message to the tenth, scrolls so the first is out of view, and runs `Copy`
- **THEN** the clipboard holds the text from the first message to the tenth

### Requirement: A selection whose message leaves
When a message a conversation selection starts or ends in leaves the conversation (trimmed from the log, a replay's reset, a rewind, a clear), the selection SHALL be cleared. Showing another conversation (a subagent's, or the main one again) SHALL clear it too.

#### Scenario: A trimmed message
- **WHEN** a selection starts in entry 3 and the log is trimmed through entry 3
- **THEN** nothing is selected in the conversation

#### Scenario: Showing a subagent's conversation
- **WHEN** text is selected in the main conversation and the user presses a subagent's line to show its conversation
- **THEN** nothing is selected

### Requirement: Dragging a selection past the conversation's edge
While a selection drag is held with the pointer above or below the conversation, the conversation SHALL scroll toward the pointer, faster the farther the pointer is, and the selection SHALL extend to the text that comes into view. While a selection drag is held the conversation SHALL NOT follow its end as messages arrive; after the release it SHALL follow as before.

#### Scenario: Drag below the end of the view
- **WHEN** a conversation is longer than its view and scrolled to its top, and the user presses in the first message and holds the pointer below the conversation
- **THEN** the conversation scrolls down while the pointer is held there, and the selection grows to the text in view

#### Scenario: A reply arriving during a drag
- **WHEN** the conversation follows its end, the user is dragging a selection in the last message, and a new message arrives
- **THEN** the text under the pointer doesn't move until the release

### Requirement: Finishing a selection in the conversation copies it to the primary selection
Finishing a non-empty selection in the conversation (the release of a drag, a double-click or a triple-click) SHALL copy it to the primary selection, and to the clipboard as well when `copy_on_select` is enabled, as finishing a terminal selection does. The setting in effect when the selection finishes SHALL decide.

#### Scenario: Middle-click into another tab
- **WHEN** `copy_on_select` is off, the user selects `cargo test` in an agent message, and middle-clicks in a terminal tab of the same window
- **THEN** `cargo test` is pasted into the terminal, and the clipboard is unchanged

#### Scenario: Copy on select
- **WHEN** `copy_on_select` is on and the user double-clicks `cargo` in an agent message
- **THEN** the clipboard holds `cargo`
