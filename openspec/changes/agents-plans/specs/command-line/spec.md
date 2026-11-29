## ADDED Requirements

### Requirement: Plans in the dump
An agent zone's dump SHALL print a `--- plan` line per plan before the conversation's entries, after the session's commands, options, usage and session info: its id, its kind, whether plans show open, and its progress and current step, or its title, path and text. A checklist's line SHALL be followed by a `--- plan-item` line per item, open or closed. Texts SHALL be escaped onto one line, and `--wait-for` SHALL match these lines.

#### Scenario: A Markdown plan in the dump
- **WHEN** the fake ACP agent reports a plan `design` as Markdown `# Migration` and a line below it, with the path `/p/PLAN.md`, and the dump is taken
- **THEN** the dump has `--- plan id="design" kind=markdown open=no title="Migration" path="/p/PLAN.md"` followed by the text, escaped, and no `--- plan-item` line for it

#### Scenario: A checklist in the dump
- **WHEN** the fake ACP agent reports an unnamed plan of two items, `Read the test` completed and `Fix it` in progress, and the dump is taken
- **THEN** the dump has `--- plan id="" kind=items done=1 total=2 open=no current="Fix it"`, then `--- plan-item plan="" index=0 status=completed priority=medium "Read the test"` and `--- plan-item plan="" index=1 status=in-progress priority=medium "Fix it"`

#### Scenario: Waiting for the plan to finish
- **WHEN** Brindle runs with `--wait-for 'done=2 total=2'` against a fake ACP agent that completes both items after a delay
- **THEN** the later steps run once both are completed

#### Scenario: Dismissed by an action
- **WHEN** Brindle runs `--action agent_dismiss_plan --dump-screen-after 2` while a plan shows
- **THEN** the dump has no `--- plan` line

#### Scenario: Opened by an action
- **WHEN** Brindle runs `--action toggle_agent_plan --dump-screen-after 2` while a plan shows
- **THEN** the plan's line has `open=yes`
