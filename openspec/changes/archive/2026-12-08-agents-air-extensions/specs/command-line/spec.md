# Spec Delta

## ADDED Requirements

### Requirement: Failure records in the dump
In an agent zone's dump, a failure entry SHALL be a `--- entry N failure` line with its severity, category, revision, the actions its alert shows, its reason when it has one, and its title, followed by its details on a `--- failure-details` line when it has them.

#### Scenario: A rate limit
- **WHEN** the agent reports an error record `limit` revision 2 offering `retry`, titled `Rate limited`, no turn runs, and the dump is taken
- **THEN** the dump has `--- entry N failure severity=error category=limit revision=2 actions=retry "Rate limited"`

### Requirement: Compactions in the dump
In an agent zone's dump, a compaction entry SHALL be a `--- entry N compaction` line with its status, its trigger, tokens before and after and duration when known, its error when it failed, and its summary's length in bytes.

#### Scenario: A compaction
- **WHEN** an automatic compaction completed from 180000 to 42000 tokens in 5300 ms with a 900-byte summary, and the dump is taken
- **THEN** the dump has `--- entry N compaction status=completed trigger=automatic before=180000 after=42000 took=5300 summary=900`

### Requirement: The predicted prompt in the dump
In an agent zone's dump, a `--- suggestion "TEXT"` line SHALL follow the `--- prompt` line while the predicted prompt's button shows, TEXT the whole prediction.

#### Scenario: A prediction shown
- **WHEN** no turn runs, the agent predicted `Run the tests`, and the dump is taken
- **THEN** the dump has `--- suggestion "Run the tests"`

#### Scenario: No button while a turn runs
- **WHEN** the session holds a prediction, a turn is working, and the dump is taken
- **THEN** the dump has no `--- suggestion` line

### Requirement: AIR fields on option, tool, permission and command lines
In an agent zone's dump, an option's `--- option` line SHALL add ` recommended="VALUE"` when the agent recommends a choice, a tool call's `--- entry` line SHALL add ` hint=command|mcp|skill` when it has a hint and, for a command's, ` command-title="…"`, its title staying the call's own, a permission's SHALL add ` description="…"` when it has one, and the `--- commands` line SHALL add ` skills=N` when some commands are skills.

#### Scenario: A recommended model
- **WHEN** the agent's model option recommends `sonnet`, and the dump is taken
- **THEN** its `--- option` line has `recommended="sonnet"`

#### Scenario: An MCP call
- **WHEN** the agent reports an MCP tool call, and the dump is taken
- **THEN** its `--- entry` line has `hint=mcp`

#### Scenario: A described command
- **WHEN** the agent runs `cargo test` described as `Run the tests`, and the dump is taken
- **THEN** its `--- entry` line has `hint=command command-title="Run the tests"` and ends with `"cargo test"`
