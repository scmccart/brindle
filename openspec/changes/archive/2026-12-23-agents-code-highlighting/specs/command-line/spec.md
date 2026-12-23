## ADDED Requirements

### Requirement: The UI token export carries the code colours
`--export-ui-tokens` SHALL also set, in each built-in theme's rule, the seven colours of a highlighted code block's roles (`--code-comment`, `--code-keyword`, `--code-string`, `--code-constant`, `--code-entity`, `--code-variable`, `--code-tag`), as Brindle's window set draws them in that theme.

#### Scenario: Export the code colours
- **WHEN** the user runs `brindle --export-ui-tokens`
- **THEN** every built-in theme's rule sets the seven `--code-*` colours, and the process exits 0 without opening a window
