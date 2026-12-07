## ADDED Requirements

### Requirement: An edit doesn't restart an agent profile's zones
When an agent profile changes while zones of it are open, from the settings dialog or in the config file, each of those zones SHALL keep its running agent, its session, its endpoint and its conversation. The profile's theme and font size SHALL apply to those zones at once, and a rename from the settings dialog SHALL be followed by them (see "Per-profile appearance" and "Renamed profiles keep their tabs").

#### Scenario: Arguments changed under a running agent
- **WHEN** an agent zone of `Agent` is ready, and the user changes `Agent`'s arguments and saves
- **THEN** the zone's agent keeps running on its session, with its conversation

#### Scenario: Font size changed
- **WHEN** an agent zone of `Agent` is open, and the user sets `Agent`'s font size to 18 and saves
- **THEN** the zone's conversation and prompt input draw at size 18

### Requirement: Which agents an agent profile's edit reaches
An agent profile's changed command, arguments, environment or `terminals` SHALL apply to each agent of the profile started afterwards: a new zone or a split, a stopped zone's New conversation, and Continue conversation of an agent that ended. A changed directory SHALL apply to new zones, since a continued conversation runs in its own. Changed starting `options` SHALL apply to new conversations only.

#### Scenario: A split after an edit
- **WHEN** an agent zone of `Agent` is ready, and the user changes `Agent`'s arguments, saves and splits the zone
- **THEN** the new zone runs the agent with the new arguments

#### Scenario: Continue after an edit
- **WHEN** an agent zone's agent has exited, the user changes its profile's environment, and then presses Continue conversation
- **THEN** the agent is started again with the new environment, continuing the conversation

#### Scenario: Starting options added while a zone is open
- **WHEN** an agent zone of `Claude` is ready, and the user adds the starting option `mode` `plan` to `Claude` and saves
- **THEN** the zone's options are as they were, and a new tab of `Claude` starts its conversation in plan mode

### Requirement: An agent profile's remote target edit reaches new tabs
A changed remote target of an agent profile SHALL apply to new tabs of the profile. An open zone, and its splits of the same profile, SHALL stay on the endpoint the zone runs on.

#### Scenario: Remote target changed
- **WHEN** an agent zone of `Claude` runs on SSH host `A8`, and the user changes `Claude`'s host to `B9` and saves
- **THEN** the zone stays on `A8`, a split of it of `Claude` runs on `A8`, and a new tab of `Claude` runs on `B9`
