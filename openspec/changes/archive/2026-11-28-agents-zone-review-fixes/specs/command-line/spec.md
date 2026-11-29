## MODIFIED Requirements

### Requirement: Tool call rows in the dump
In an agent zone's dump, a tool call's `--- entry` line SHALL say, after its status and before its title, whether its row is open (`open=yes`, `open=no`, `open=permission` while a pending permission request shows its detail, or `open=none` when it has nothing to open) and how many content items it holds (`items=N`).

#### Scenario: A running tool call
- **WHEN** the fake ACP agent reports a tool call with one diff as in progress, with the default settings, and the dump is taken
- **THEN** the tool call's `--- entry` line has `open=no items=1`

#### Scenario: A running tool call with rows open while they run
- **WHEN** the config sets `tool_details = "open"`, the fake ACP agent reports a tool call with one diff as in progress, and the dump is taken
- **THEN** the tool call's `--- entry` line has `open=yes items=1`

#### Scenario: A finished tool call
- **WHEN** the fake ACP agent then reports that tool call as completed, and the dump is taken
- **THEN** the tool call's `--- entry` line has `open=no items=1`

## ADDED Requirements

### Requirement: Reviews in the dump
A review row's `--- entry` line SHALL give, after its summary, ` review=` and the review's status (`in_progress`, `approved`, `aborted`, or `other:NAME` for another word), then ` risk=` and the risk level when the review has one. Another tool call's line SHALL carry neither field.

#### Scenario: An approved review
- **WHEN** the fake ACP agent completes a `think` tool call `Guardian Review` with a raw result whose review is `approved` with risk level `low`, and the dump is taken
- **THEN** the tool call's `--- entry` line has `summary="approved · risk low" review=approved risk=low "Guardian Review"`

#### Scenario: A review in progress
- **WHEN** the fake ACP agent reports that tool call in progress, its raw input's review `inProgress` with no risk level, and the dump is taken
- **THEN** the tool call's `--- entry` line has `review=in_progress` and no `risk=`

#### Scenario: A review a stop aborted
- **WHEN** the user presses escape while that review runs, and the fake ACP agent fails the tool call with no raw input and a raw result whose review is `aborted`, then ends the turn `cancelled`
- **THEN** the tool call's `--- entry` line has `status=failed`, `summary="aborted" review=aborted` and no `risk=`
