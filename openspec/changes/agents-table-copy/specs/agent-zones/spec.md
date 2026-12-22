## ADDED Requirements

### Requirement: Copying a table
Each table drawn as a grid in an agent message or thought SHALL show two buttons in a header above its first row, `Copy Markdown` and `Copy HTML`, without the pointer over it. Each SHALL put the whole table on the clipboard as plain text, however long the table is, and SHALL leave focus and the conversation's selection as they were. A table still streaming SHALL be copied as it is so far.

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

### Requirement: What a table's HTML holds
A table copied as HTML SHALL hold only `table`, `thead`, `tbody`, `tr`, `th`, `td`, `strong`, `em`, `del`, `code`, `br` and `a` elements, with no `style`, `class` or alignment attribute; `href` SHALL be the only attribute. Text SHALL be escaped, so nothing the agent wrote becomes markup. A cell's `<br>` SHALL be a `br`. Only a link to an `http`, `https` or `mailto` target SHALL be an `a`; any other SHALL be its text alone.

#### Scenario: Markup in a cell
- **WHEN** a cell's text is `<script>x</script> & "y"`
- **THEN** the HTML holds `&lt;script&gt;x&lt;/script&gt; &amp;` and no `script` element

#### Scenario: A line break
- **WHEN** a cell holds `one<br>two`
- **THEN** its HTML is `one<br>two`

#### Scenario: A link
- **WHEN** a cell holds `[docs](https://example.com/?a=1&b=2)`
- **THEN** the HTML holds `<a href="https://example.com/?a=1&amp;b=2">docs</a>`

#### Scenario: A link that runs code
- **WHEN** a cell holds `[docs](javascript:alert(1))`
- **THEN** the HTML holds `docs` and no `a` element

#### Scenario: Aligned columns
- **WHEN** a table's second column is aligned to the end
- **THEN** its HTML has no alignment, class or style on any element

### Requirement: Copying the last table from the keyboard
The actions `copy_last_table_markdown` and `copy_last_table_html`, listed in the command palette as "Copy Last Table as Markdown" and "Copy Last Table as HTML" with no default key, SHALL copy the last table of the latest agent message that has one, exactly as its buttons do. When no agent message has a table, the clipboard SHALL be left unchanged.

#### Scenario: From the palette
- **WHEN** the agent's last message holds two tables and the user runs Copy Last Table as Markdown
- **THEN** the clipboard holds the second table's Markdown

#### Scenario: No table
- **WHEN** no agent message in the zone holds a table and the user runs Copy Last Table as HTML
- **THEN** the clipboard is unchanged
