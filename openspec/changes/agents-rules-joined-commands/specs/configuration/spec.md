## ADDED Requirements

### Requirement: The warning about a deny rule with runs
When a config is read with a `deny` rule that goes by `runs`, the window's notice line SHALL say that another way to start the program is asked about and not denied, and name `mentions`. It SHALL NOT say so of a joined command, whose parts the rule is tried on.

#### Scenario: What the warning says
- **WHEN** the config is saved with the rule deny `runs("rm")`
- **THEN** the notice line names the rule and `mentions`, and gives `env rm` as an example

#### Scenario: What it says holds
- **WHEN** an agent asks to run `cd x && rm y`, and then `env rm y`, with that rule
- **THEN** the first is denied, and the second waits for a person

### Requirement: The warning about what a joined command's parts don't show
When a config is read with an `allow` rule that goes by what a command's text must not hold or be, or by its length, and by no `runs` that must hold with it, the window's notice line SHALL say that a joined command is tried part by part and may pass such a test, and name `runs`. It SHALL NOT say so of `mentions` alone, since a word of the whole is a word of a part.

#### Scenario: A text that must not be there
- **WHEN** the config is saved with the rule allow `.kind == "execute" and (.command | contains("| sh") | not)`
- **THEN** the notice line names the rule, says that `a | sh` passes such a test, and names `runs`

#### Scenario: Beside runs
- **WHEN** the config is saved with the rule allow `runs("cargo test") and (.command | contains("--") | not)`
- **THEN** there is no such warning
