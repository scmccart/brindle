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
A rule with an unknown decision, an unknown key, or a filter that can't be read, and a list past its bounds, SHALL be named on the config line, with the list, the rule's number or name, and its line. The rest of the config SHALL load. Until the config is fixed, no rule of any list SHALL allow a request in a session that has that list. Its `deny` and `ask` rules that can be read SHALL apply.

#### Scenario: One bad rule
- **WHEN** the second of three rules in `[[agent.rules]]` has a filter with a missing bracket
- **THEN** the config line names rule 2 of `agent.rules`, the theme, fonts, and profiles of the file are used, and every permission request that no `deny` rule denies is shown to the user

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

### Requirement: Detached sessions follow the config
Once Brindle is connected to a server that takes permission rules, every agent session there that no client has SHALL end with the rules the config gives its profile now, whatever happened to a connection, a server, or Brindle since they last changed. When the config has no such profile, or doesn't have that remote, no rule SHALL allow a request of the session.

#### Scenario: A rule removed while the connection is lost
- **WHEN** the user removes an `allow` rule while Brindle has lost its connection to a remote with a detached session of the profile, and the connection comes back
- **THEN** the next request that the rule would have allowed waits for a person

#### Scenario: Changed while Brindle was closed
- **WHEN** a profile with an `allow` rule is taken out of the config while Brindle is closed, and Brindle then starts and connects to a server with a detached session of that profile
- **THEN** no rule allows a request of that session any more

#### Scenario: A remote taken out of the config
- **WHEN** the user takes a remote out of the config while a tab is still open on it, and changes a rule later
- **THEN** no rule allows a request of a detached session on that remote

### Requirement: Warnings about a permission rule
When a config is read with an `allow` rule that reads only a part of a command, that goes by a word anywhere in one, that goes by `runs` being false, that names a command and no directory, that reads words the agent chooses, or that allows everything, the window's notice line SHALL say so once, naming the rule. The rule SHALL apply.

#### Scenario: The start of a command
- **WHEN** the config is saved with the rule allow `.command | startswith("git ")`
- **THEN** the notice line names the rule and suggests `runs`

#### Scenario: Any command but one
- **WHEN** the config is saved with the rule allow `runs("rm") | not`
- **THEN** the notice line names the rule, and says that another name of the program passes it

### Requirement: Warnings about a rule that denies or asks
When a config is read with a `deny` or `ask` rule that fails on some requests, or whose `inside` misses or matches requests it seems not to, the window's notice line SHALL say so once, naming the rule. The rule SHALL apply. What a warning advises in its place SHALL do what the warning says of it.

#### Scenario: A deny that fails on an edit
- **WHEN** the config is saved with the rule deny `.command | ascii_downcase | contains("rm")`
- **THEN** the notice line names the rule, and says that it fails on a request with no command

#### Scenario: A deny that misses one file of two
- **WHEN** the config is saved with the rule deny `inside("/w/secret")`
- **THEN** the notice line names the rule, and says that it misses a request with only some of its paths inside

#### Scenario: What is advised instead
- **WHEN** the config is saved with the rule deny `.paths[] | ascii_downcase | contains("secret")`
- **THEN** no warning is shown, and an edit of `secret/x`, `/w//secret/x`, or `/w/a` and `/w/secret/x` together receives the `reject_once` option
