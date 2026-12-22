## ADDED Requirements

### Requirement: Copying a table
Each table drawn as a grid in an agent message or thought, in the main conversation or a subagent's, SHALL show two buttons in a header above its first row, `Copy Markdown` and `Copy HTML`, without the pointer over it. Each SHALL put the whole table, as the agent wrote its cells, on the clipboard as plain text, however long the table is, and SHALL leave focus where it was.

#### Scenario: Markdown
- **WHEN** the agent's message holds a table with header `| name | size |`, delimiter row `| :--- | ---: |` and the row `| **a** | 1 |`, and the user presses `Copy Markdown`
- **THEN** the clipboard holds that header, a delimiter row with the same alignments, and the row with `**a**`, asterisks included, one line each

#### Scenario: HTML
- **WHEN** the user presses `Copy HTML` on that table
- **THEN** the clipboard holds, as text, a `table` element with the header's `th` cells in a `thead` and the row's `td` cells in a `tbody`, the first `td` holding `<strong>a</strong>`

#### Scenario: A long table
- **WHEN** the message holds a table with 1,000 body rows, and the user presses `Copy HTML`
- **THEN** the clipboard holds one `table` element with all 1,000 rows, and the table shows its buttons once, above its header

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

### Requirement: A table is copied as it is now
A table still streaming SHALL be copied with every row that has come, drawn or not yet. A press on a button is a press in the zone that starts no selection, so it SHALL clear the conversation's selection, as a press on a code block's copy button does.

#### Scenario: A press clears the selection
- **WHEN** text of the message is selected and the user presses a table's `Copy Markdown`
- **THEN** the table is copied, focus is where it was, and nothing is selected

#### Scenario: Rows not yet drawn
- **WHEN** rows of a streaming table have come within a frame of the last draw, and the user presses `Copy Markdown`
- **THEN** the clipboard holds the table with those rows too

#### Scenario: A message that arrives in chunks
- **WHEN** a long message arrives in the transcript's chunks and one ends inside a table row, and the user presses `Copy Markdown`
- **THEN** the clipboard holds the table with every row that has come, the cut row as far as it goes and padded to the columns

#### Scenario: A table drawn as code
- **WHEN** a table has more columns than the grid draws, so the conversation shows it as a code block, and an earlier table in the message is a grid
- **THEN** the code block has no table buttons, and Copy Last Table as Markdown copies the earlier grid

### Requirement: What a table's HTML holds
A table copied as HTML SHALL hold only `table`, `thead`, `tbody`, `tr`, `th`, `td`, `strong`, `em`, `del`, `code`, `br` and `a` elements, and no attribute but `href`. Text SHALL be escaped, so nothing the agent wrote becomes markup. A cell's `<br>` SHALL be a `br`. Only a link to an `http`, `https` or `mailto` target SHALL be an `a`, a bare URL the conversation draws as a link included; any other SHALL be its text alone.

#### Scenario: Markup in a cell
- **WHEN** a cell's text is `<script>x</script> & "y"`
- **THEN** the HTML holds `&lt;script&gt;x&lt;/script&gt; &amp;` and no `script` element

#### Scenario: A line break
- **WHEN** a cell holds `one<br>two`
- **THEN** its HTML is `one<br>two`

#### Scenario: A link
- **WHEN** a cell holds `[docs](https://example.com/?a=1&b=2)`
- **THEN** the HTML holds `<a href="https://example.com/?a=1&amp;b=2">docs</a>`

#### Scenario: A bare URL
- **WHEN** a cell holds `https://example.com/x`
- **THEN** the HTML holds `<a href="https://example.com/x">https://example.com/x</a>`

#### Scenario: A link with no text
- **WHEN** a cell holds `[](https://example.com)`
- **THEN** the HTML shows the target as the link's text, as the conversation does

#### Scenario: A hostile bare URL
- **WHEN** a cell holds `javascript:alert(1)` or `https://e.example/"onmouseover="x`
- **THEN** the HTML has no `a` to `javascript:`, and no attribute but `href` anywhere

#### Scenario: A link that runs code
- **WHEN** a cell holds `[docs](javascript:alert(1))`
- **THEN** the HTML holds `docs` and no `a` element

#### Scenario: Aligned columns
- **WHEN** a table's second column is aligned to the end
- **THEN** its HTML has no alignment, class or style on any element

### Requirement: Copying the last table from the keyboard
The actions `copy_last_table_markdown` and `copy_last_table_html`, listed in the command palette as "Copy Last Table as Markdown" and "Copy Last Table as HTML" with no default key, SHALL copy the last table drawn as a grid of the latest agent message that has one, of the main conversation, exactly as its buttons do. When no agent message has a table, the clipboard SHALL be left unchanged.

#### Scenario: From the palette
- **WHEN** the agent's last message holds two tables and the user runs Copy Last Table as Markdown
- **THEN** the clipboard holds the second table's Markdown

#### Scenario: No table
- **WHEN** no agent message in the zone holds a table and the user runs Copy Last Table as HTML
- **THEN** the clipboard is unchanged
