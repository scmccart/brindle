## ADDED Requirements

### Requirement: Permission rules for every agent
The config SHALL accept `[[agent.rules]]`, a list of permission rules for every agent profile, local and remote. A rule SHALL have a `decision` of `allow`, `ask`, or `deny` and a filter `when`, and MAY have a `name`. A filter SHALL be written in jq's syntax and use only the parts Brindle documents for rules. A list SHALL hold at most 256 rules, 4 KiB for each filter, and 64 KiB in all.

#### Scenario: A rule
- **WHEN** the config has `[[agent.rules]]` with `decision = "allow"` and `when = 'runs("cargo test")'`
- **THEN** no config error shows, and each agent session Brindle starts has the rule

#### Scenario: Part of jq that rules don't have
- **WHEN** a rule's `when` is `[range(1e12)]`
- **THEN** the config line names the list, the rule, its line, and `range` as something a rule can't use

### Requirement: A permission rule that can't be used
A rule with an unknown decision, an unknown key, or a filter that can't be read, and a list past its bounds, SHALL be named on the config line, with the list, the rule's number or name, and its line. The rest of the config SHALL load. No rule of that list SHALL apply, and no rule of any list SHALL allow a request in a session that has it, until the config is fixed.

#### Scenario: One bad rule
- **WHEN** the second of three rules in `[[agent.rules]]` has a filter with a missing bracket
- **THEN** the config line names rule 2 of `agent.rules`, the theme, fonts, and profiles of the file are used, and every permission request is shown to the user

#### Scenario: The config can't be read at all
- **WHEN** the user saves a config with a syntax error while an agent session with rules is attached
- **THEN** the session's rules count as broken, and its next request is shown to the user

### Requirement: Permission rules reload
Saving the config SHALL give the agent sessions the new rules when they differ, the ones attached and the detached ones on every server Brindle is connected to, for later requests only. The window SHALL say that the rules changed on its notice line.

#### Scenario: A rule removed
- **WHEN** the user removes an `allow` rule from the config and saves
- **THEN** the next request it would have allowed is shown to the user, without a restart

#### Scenario: Something else changed
- **WHEN** the user changes only the theme and saves
- **THEN** no session is given rules, and no notice speaks of them

### Requirement: Warnings about a permission rule
When a config is read with an `allow` rule that reads only the start or a part of a command, that reads words the agent chooses, or that allows everything, the window's notice line SHALL say so once, naming the rule. The rule SHALL apply.

#### Scenario: The start of a command
- **WHEN** the config is saved with the rule allow `.command | startswith("git ")`
- **THEN** the notice line names the rule and suggests `runs`
