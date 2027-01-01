## MODIFIED Requirements

### Requirement: Failed command mark
When `mark_failed_commands` is on (the default), a terminal SHALL draw a thin vertical bar in the theme's red (ANSI color 1) at the left edge of the grid, beside the rows from a command's prompt start to its command start, for every visible command that finished with a non-zero exit status. The bar SHALL NOT cover text in a padded terminal, and it SHALL scroll with its prompt. No bar SHALL be drawn while the alternate screen is up.

#### Scenario: Failure marked
- **WHEN** the user runs `false` and then `true`
- **THEN** a red bar appears beside the `false` prompt and none beside the `true` prompt

#### Scenario: Turned off
- **WHEN** `mark_failed_commands = false`
- **THEN** no bars are drawn

#### Scenario: A full-screen program
- **WHEN** the user runs `false`, and then opens and quits `vim`
- **THEN** no bar is drawn while `vim` is open, and the bar beside the `false` prompt is back once it quits
