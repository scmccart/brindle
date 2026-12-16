## ADDED Requirements

### Requirement: An agent profile says whether its zones share an agent process
An agent profile SHALL accept `share_process`, a boolean, `true` by default. While it is `true`, the profile's zones on one host share one agent process when they would start it the same way; with `false` each of its zones runs its own agent process, a fork's zone included, so an agent that won't load a fork another of its processes holds (Codex) can't continue the fork while the source's agent runs. `share_process` on a terminal profile SHALL be a config error naming the profile.

#### Scenario: Sharing by default
- **WHEN** an agent profile sets no `share_process`, and two of its zones are opened
- **THEN** both zones' sessions are listed with the same agent pid

#### Scenario: Sharing turned off
- **WHEN** an agent profile sets `share_process = false`, and two of its zones are opened
- **THEN** the two zones' sessions are listed with different agent pids

#### Scenario: share_process on a terminal profile
- **WHEN** a terminal profile named `Shell` sets `share_process = false`
- **THEN** the config line reports that `share_process` applies only to agent profiles, naming `Shell`, and Brindle starts with the default settings

## MODIFIED Requirements

### Requirement: Which agents an agent profile's edit reaches
An agent profile's changed command, arguments, environment, `terminals` or `share_process` SHALL apply to each agent of the profile started afterwards: a new zone or a split, a stopped zone's New conversation, and Continue conversation of an agent that ended. Such an agent SHALL NOT join an agent process started before the change. A changed directory SHALL apply to new zones, since a continued conversation runs in its own. Changed starting `options` SHALL apply to new conversations only.

#### Scenario: A split after an edit
- **WHEN** an agent zone of `Agent` is ready, and the user changes `Agent`'s arguments, saves and splits the zone
- **THEN** the new zone runs the agent with the new arguments, in an agent process of its own, and the first zone keeps its agent

#### Scenario: Continue after an edit
- **WHEN** an agent zone's agent has exited, the user changes its profile's environment, and then presses Continue conversation
- **THEN** the agent is started again with the new environment, continuing the conversation

#### Scenario: Starting options added while a zone is open
- **WHEN** an agent zone of `Claude` is ready, and the user adds the starting option `mode` `plan` to `Claude` and saves
- **THEN** the zone's options are as they were, and a new tab of `Claude` starts its conversation in plan mode
