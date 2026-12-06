## ADDED Requirements

### Requirement: Which notices a conversation draws
An agent zone SHALL draw a notice according to the `[agent] transcript` setting:
- at `verbose`, every notice;
- at `normal`, every notice except `detail` ones;
- at `quiet`, only warnings and errors whose weight is `normal`.

Messages, thoughts, tool calls, permissions, plans and alerts SHALL be drawn at every setting. A changed setting SHALL apply to open zones without restarting them. A hidden notice SHALL stay in the session's log.

#### Scenario: Normal hides bookkeeping
- **WHEN** the setting is `normal` and the log holds the `detail` notice `the agent offered 112 commands; 100 are kept`
- **THEN** the conversation doesn't show it

#### Scenario: Verbose shows it
- **WHEN** the user changes the setting to `verbose` and the config reloads
- **THEN** the open zone shows the notice where it sits in the log

#### Scenario: Quiet keeps warnings
- **WHEN** the setting is `quiet`, and the log holds the `info` notice `Mode: Plan` and a `warning` that a permission request was answered cancelled
- **THEN** the conversation shows the warning and not `Mode: Plan`

### Requirement: Toggle Detail Notices
The command palette's Toggle Detail Notices SHALL make the focused agent zone draw every notice its setting hides, and run again SHALL hide them again. It SHALL apply to that zone only and last until the zone closes.

#### Scenario: Showing hidden notices in one zone
- **WHEN** the setting is `normal`, two agent zones hold `detail` notices, and the user runs Toggle Detail Notices in the first
- **THEN** the first zone shows its `detail` notices and the second doesn't
