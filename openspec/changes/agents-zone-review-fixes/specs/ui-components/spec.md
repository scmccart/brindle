## MODIFIED Requirements

### Requirement: Tool rows
A tool row SHALL be one line: an icon the owner chooses, a title cut with an ellipsis, an optional summary the owner gives, and a status badge reading pending, running, done or failed, the failed one in the destructive colour. A title holding line breaks SHALL be shown as one line, each run of breaks as a space, and SHALL NOT make the row taller than one line. When the owner says the row opens, it SHALL also show a chevron for whether it is open, and a primary press on the line SHALL ask the owner to flip it; the owner SHALL hold that state and draw the content. It SHALL take no focus.

#### Scenario: Long title
- **WHEN** a tool row's title is wider than the row
- **THEN** the title is cut with an ellipsis, and the summary and the status badge stay whole

#### Scenario: A title of several lines
- **WHEN** a tool row's title holds 10 line feeds
- **THEN** the row is as tall as a row with a one-line title, and its title is one line cut with an ellipsis

#### Scenario: Asked to open
- **WHEN** a closed tool row that opens is pressed
- **THEN** the owner is asked to open it, and nothing is drawn below the line until the owner does

#### Scenario: A row that doesn't open
- **WHEN** the owner gives no open state
- **THEN** the row shows no chevron, and a press on it does nothing

### Requirement: Diff block lines
Each line of a diff block SHALL show a sign column, the old and the new line number, and its text in the code family the owner names. Context lines SHALL be on the `muted` colour, as a code block's text is, added lines on the `diff_added` colour and removed lines on the `diff_removed` colour, and the sign column SHALL mark them too, so colour is never the only cue. The block SHALL take its colours from the active token set, so it follows a zone's theme scope. Each line SHALL be a whole number of device pixels tall, so that consecutive lines meet with no gap and no overlap, wrapped or not, at any scale and at any offset of the block.

#### Scenario: Signs as well as colours
- **WHEN** a diff block draws one added and one removed line
- **THEN** the added line shows `+` on the added colour and the removed line shows `−` on the removed colour

#### Scenario: Line numbers
- **WHEN** a diff block draws a hunk starting at old line 10 and new line 12
- **THEN** its first context line shows 10 and 12

#### Scenario: Wrapped lines meet
- **WHEN** a diff block draws 13 added lines, two of them wrapping, at a fractional offset from the window's top
- **THEN** each line's bottom is the next line's top, and no background shows between them
