# Spec Delta

## MODIFIED Requirements

### Requirement: Which agents an agent profile's edit reaches
An agent profile's changed command, arguments, environment, `terminals` or `share_process` SHALL apply to each agent of the profile started afterwards: a new zone or a split, a stopped zone's New session, and Continue session of an agent that ended. Such an agent SHALL NOT join an agent process started before the change. A changed directory SHALL apply to new zones, since a continued session runs in its own. Changed starting `options` SHALL apply to new sessions only.

#### Scenario: A split after an edit
- **WHEN** an agent zone of `Agent` is ready, and the user changes `Agent`'s arguments, saves and splits the zone
- **THEN** the new zone runs the agent with the new arguments, in an agent process of its own, and the first zone keeps its agent

#### Scenario: Continue after an edit
- **WHEN** an agent zone's agent has exited, the user changes its profile's environment, and then presses Continue session
- **THEN** the agent is started again with the new environment, continuing the session

#### Scenario: Starting options added while a zone is open
- **WHEN** an agent zone of `Claude` is ready, and the user adds the starting option `mode` `plan` to `Claude` and saves
- **THEN** the zone's options are as they were, and a new tab of `Claude` starts its session in plan mode
