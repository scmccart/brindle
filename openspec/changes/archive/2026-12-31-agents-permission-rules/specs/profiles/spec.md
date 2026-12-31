## ADDED Requirements

### Requirement: An agent profile's permission rules
An agent profile SHALL accept `[[profiles.rules]]`, a list of permission rules of the same form as `[[agent.rules]]`. A session of the profile SHALL have both lists, and neither SHALL replace the other. `rules` on a terminal profile SHALL be ignored and named on the config line. A write of the profile from the settings dialog, and moving it there, SHALL keep its rules, and give them to no other profile.

#### Scenario: Both lists
- **WHEN** `[[agent.rules]]` denies `mentions("sudo")`, the profile `Claude` allows `runs("make")`, and its agent asks to run `make` and then `sudo make`
- **THEN** the first is allowed and the second denied

#### Scenario: Another profile
- **WHEN** only the profile `Claude` allows `runs("make")`, and an agent of the profile `Codex` asks to run `make`
- **THEN** the request is shown to the user

#### Scenario: A profile taken out of the config
- **WHEN** a session of the profile `Claude` runs, and the user removes that profile from the config
- **THEN** no rule allows a request of that session any more

#### Scenario: Edited in settings
- **WHEN** the user changes the theme of a profile with two rules in the settings dialog
- **THEN** the file still has both rules, with their comments

### Requirement: Permission rules of agent profiles that share a name
When several agent profiles have one name and any of them has permission rules, the config line SHALL name them, and no rule SHALL allow a request of a session that knows its profile by that name.

#### Scenario: Two profiles of one name
- **WHEN** two agent profiles are named `Claude`, one of them has a rule, and a session of either is attached
- **THEN** the config line names them, and the session's next request that the rule would have allowed is shown to the user
