## MODIFIED Requirements

### Requirement: Agent zone entry names
An agent zone's entries SHALL be named `entry:N`, `copy-message:N`, `thought:N`, `tool:N` (a tool call's line) and `steps:N` (a step group's summary), N as the entry lines number them, and a part's items `copy-code:N.P.K`, `copy-table-md:N.P.K`, `copy-table-html:N.P.K`, `link:N.P.K` and `citation:N.P.K`, as the `--- block`, `--- link` and `--- citation` lines number them, K from 0 in their order.

#### Scenario: A thought's trigger
- **WHEN** an agent zone shows thought 2 closed, and Brindle runs with `--click @thought:2 --dump-screen-after 3`
- **THEN** the dump's entry line for 2 reads `thought open=true`

#### Scenario: A code block's copy button
- **WHEN** agent message 2's second part is a code block, and Brindle runs with `--click @copy-code:2.1.0 --action text_input_paste --dump-screen-after 4`
- **THEN** the dump's `--- input` line holds that block's code exactly

#### Scenario: A table's copy button
- **WHEN** agent message 2's first part is a table, and Brindle runs with `--click @copy-table-md:2.0.0 --action text_input_paste --dump-screen-after 4`
- **THEN** the dump's `--- input` line holds that table's Markdown
