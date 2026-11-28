## ADDED Requirements

### Requirement: Usage in the dump
In an agent zone's dump, while its conversation has a usage, the dump SHALL print `--- usage used=N size=N percent=P|none level=normal|high label="TEXT"` after the `--- option` lines and before the first `--- entry` line: the tokens used and the window's size, the share shown (`none` for a window of size 0), whether it is marked nearly full, and the text shown under the prompt input. `--wait-for` SHALL match it.

#### Scenario: Usage in the dump
- **WHEN** the fake ACP agent reports 29754 tokens of 400000, and the dump is taken
- **THEN** the dump has `--- usage used=29754 size=400000 percent=7 level=normal label="Context 7% · 29.8k/400k"`

#### Scenario: Waiting for a full window
- **WHEN** Brindle runs `--wait-for 'level=high'` against a fake ACP agent that later reports 340000 tokens of 400000
- **THEN** the later steps run once the usage is marked nearly full

#### Scenario: No usage
- **WHEN** the agent has sent no usage, and the dump is taken
- **THEN** the dump has no `--- usage` line
