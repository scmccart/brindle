## MODIFIED Requirements

### Requirement: Copying a table
Each table drawn as a grid in an agent message or thought, in the main conversation or a subagent's, SHALL show `Copy Markdown` and `Copy HTML` below its frame, outside it, without the pointer over it, and the frame SHALL hold only the table. Each SHALL put the whole table, as the agent wrote its cells, on the clipboard as plain text, however long the table is, and SHALL leave focus where it was.

#### Scenario: Markdown
- **WHEN** the agent's message holds a table with header `| name | size |`, delimiter row `| :--- | ---: |` and the row `| **a** | 1 |`, and the user presses `Copy Markdown`
- **THEN** the clipboard holds that header, a delimiter row with the same alignments, and the row with `**a**`, asterisks included, one line each

#### Scenario: HTML
- **WHEN** the user presses `Copy HTML` on that table
- **THEN** the clipboard holds, as text, a `table` element with the header's `th` cells in a `thead` and the row's `td` cells in a `tbody`, the first `td` holding `<strong>a</strong>`

#### Scenario: Below the table
- **WHEN** the agent's message holds a table
- **THEN** the table's frame holds the head row first, and `Copy Markdown` and `Copy HTML` are under the frame, as small muted text with no background or border, at its left edge, brighter under the pointer

#### Scenario: A long table
- **WHEN** the message holds a table with 1,000 body rows, and the user presses `Copy HTML`
- **THEN** the clipboard holds one `table` element with all 1,000 rows, and the table shows its buttons once, below its last part

#### Scenario: A long table's last part
- **WHEN** the message holds a table drawn in several parts, and the user presses `Copy Markdown` on the buttons below its last part
- **THEN** the clipboard holds the whole table, not the rows of the last part

#### Scenario: A table in a quote
- **WHEN** a quote in the message holds a table, and the user presses its `Copy Markdown`
- **THEN** the clipboard holds the table's rows without the quote's `>`

#### Scenario: Two tables
- **WHEN** the message holds two tables and the user presses the second one's `Copy Markdown`
- **THEN** the clipboard holds the second table alone

#### Scenario: A subagent's table
- **WHEN** a subagent's conversation is shown, and main's entry of the same number also holds a table
- **THEN** a press on the subagent's table's `Copy Markdown` puts the subagent's table on the clipboard

#### Scenario: A reference link
- **WHEN** a cell holds `[docs][d]` and the message defines `[d]` elsewhere
- **THEN** `Copy Markdown` holds `[docs][d]` as written, without the definition, and `Copy HTML` holds the link

#### Scenario: A streaming table
- **WHEN** a table is still arriving, drawn whole or in parts
- **THEN** its buttons are under the last row drawn, and move down with it as rows come
