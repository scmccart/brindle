## ADDED Requirements

### Requirement: A launch's starting values are its conversation's
The starting values a `brindle agent -o` launch gives SHALL apply to the conversation that launch opens, as its profile's do (see "A new conversation's starting options" and "Pending starting options"), and to no other: a later New conversation in that zone, a split of it, and a tab of the same profile SHALL start with the profile's values alone.

#### Scenario: Pending and set
- **WHEN** profile `Agent` sets no options, and the user runs `brindle agent Agent -o mode=plan -p hi`
- **THEN** the zone shows `plan` under the prompt input as pending until the agent reports its options, the agent receives the request setting its mode to `plan` before the prompt `hi`, and the conversation shows the notice `Mode: Plan`

#### Scenario: Not for the next conversation
- **WHEN** the user ran `brindle agent Agent -o mode=plan`, its agent then exited, and the user presses New conversation in that zone
- **THEN** the new conversation's agent session is started with no starting value for `mode`

#### Scenario: A value the agent doesn't offer
- **WHEN** the user runs `brindle agent Agent -o speed=fast -p hi`, and the agent offers no option `speed`
- **THEN** the conversation shows a warning notice that the starting option `speed` isn't one the agent offers, and then the user message `hi`
