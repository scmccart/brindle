## ADDED Requirements

### Requirement: Antigravity's steps are its plan
The server SHALL read an Antigravity tool call whose own `name` is `update_steps`, and whose `rawInput.steps` is a list of items that each have a non-empty string `title` and a `status` of `pending`, `in_progress` or `done`, as the session's plan `antigravity-steps`. Each newer list SHALL replace it whole, and an empty one SHALL remove it. The call SHALL be recognised by structure, never by its title, and the plan SHALL be kept as any plan is.

#### Scenario: The steps become the plan
- **WHEN** Antigravity calls `update_steps` with three steps, the first in progress, and then with the first done and the second in progress
- **THEN** the session holds one plan of three items with those statuses

#### Scenario: The call comes twice
- **WHEN** the same list arrives as the `tool_call` and again as its `tool_call_update`
- **THEN** the second sends no event

#### Scenario: An empty list
- **WHEN** Antigravity calls `update_steps` with no steps
- **THEN** the session's steps plan is removed

#### Scenario: A subagent's steps
- **WHEN** a subagent calls `update_steps`
- **THEN** its own log holds the plan, as its ACP plan would be, and the main log's plans are unchanged

#### Scenario: A replayed conversation
- **WHEN** a `session/load` replays several `update_steps` calls
- **THEN** the session holds the last list as its plan

### Requirement: A call the plan took has no row
The server SHALL leave out the tool row of an `update_steps` call only when the plan took the call. A call that differs in any way (a status it doesn't know, a missing or empty title, no list, another name, a failed call) or comes from another agent SHALL stay an ordinary tool row, and the plan SHALL stay as it was. A call that already has a row, made by a permission request for it, SHALL keep it, and the request SHALL show as usual.

#### Scenario: No row
- **WHEN** Antigravity calls `update_steps` with a well-formed list
- **THEN** the conversation has no tool row for the call

#### Scenario: A call that differs
- **WHEN** a call named `update_steps` has a step with status `blocked` or an empty title, has no list, or fails
- **THEN** it is an ordinary tool row and the plan is as it was

#### Scenario: Another agent
- **WHEN** an agent other than Antigravity makes the same call
- **THEN** it is an ordinary tool row and the session holds no plan for it

#### Scenario: A permission request for it
- **WHEN** a permission request names an `update_steps` call, and its list follows
- **THEN** the request shows as usual, the plan is set, and the call's row is updated as any call's

#### Scenario: A replay has no rows
- **WHEN** a muted `session/load` replays `update_steps` calls
- **THEN** the replay shows no row for them

### Requirement: An ACP plan wins over the steps
While a log holds, or the session has dismissed, a plan the agent sent as an ACP plan, the server SHALL read its `update_steps` calls as ordinary tool rows. An ACP plan that arrives while the steps plan is held SHALL remove the steps plan.

#### Scenario: An ACP plan arrives
- **WHEN** the agent sends an ACP plan while the steps plan is held
- **THEN** the steps plan is removed, and later `update_steps` calls are ordinary rows
