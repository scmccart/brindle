# Spec Delta

## ADDED Requirements

### Requirement: Copilot's credits in the dump
While an agent zone shows Copilot's AI credits, the dump's `--- usage` line SHALL be printed even with no usage or cost, and SHALL carry ` credits=NANO`, the summed credits in nano-units, after the cost's place and before `level=`. Its `label` SHALL be the context usage button's text, as for a usage or a cost.

#### Scenario: Copilot's credits alone
- **WHEN** the conversation has no usage and holds Copilot's credits of 1250000000 from 2 records, and the dump is taken
- **THEN** the dump has `--- usage credits=1250000000 level=normal label="1.25 AI credits"`, and its `--- session-info` line's `files=` holds the `copilot` sums as read

#### Scenario: With the usage
- **WHEN** the conversation's usage is 29754 tokens of 400000 and it holds Copilot's credits of 1250000000, and the dump is taken
- **THEN** the dump has `--- usage used=29754 size=400000 percent=7 credits=1250000000 level=normal label="7% context"`

#### Scenario: Not Copilot
- **WHEN** the agent isn't Copilot, and the dump is taken
- **THEN** no `--- usage` line has `credits=`
