## ADDED Requirements

### Requirement: The warning about a deny rule with runs
When a config is read with a `deny` rule that goes by `runs`, the window's notice line SHALL say that another way to start the program is asked about and not denied, and name `mentions`. It SHALL NOT say so of a joined command, whose parts the rule is tried on.

#### Scenario: What the warning says
- **WHEN** the config is saved with the rule deny `runs("rm")`
- **THEN** the notice line names the rule and `mentions`, and gives `env rm` as an example

#### Scenario: What it says holds
- **WHEN** an agent asks to run `cd x && rm y`, and then `env rm y`, with that rule
- **THEN** the first is denied, and the second waits for a person
