# Spec Delta

## ADDED Requirements

### Requirement: Copilot's limits in the zone
A Copilot zone SHALL show each pool read by its CLI that has a share used and a reset, read by the pool's name in place of the window's, as `Premium requests 42% · resets 12d`, under the rules of the account's limits. An unlimited or unavailable pool SHALL show nothing in the zone.

#### Scenario: Chat
- **WHEN** the read holds `Chat` at 3.5% resetting in 14 days and `Completions` unlimited
- **THEN** the card shows `Chat 3% · resets 14d` and nothing of `Completions`

#### Scenario: Beside the credits
- **WHEN** the conversation also holds Copilot's AI credits of 1250000000
- **THEN** the card shows the `Chat` section, and its `Cost` row still reads `1.25 AI credits`

### Requirement: A Copilot zone asks for its limits when shown
A Copilot zone SHALL ask its host for fresh limits when it is shown and when a turn ends while it is shown, and SHALL NOT ask while hidden.

#### Scenario: Shown
- **WHEN** the user selects the tab holding a Copilot zone
- **THEN** the zone asks its host for fresh limits for its session

#### Scenario: Hidden
- **WHEN** a Copilot zone's tab isn't shown and its turn ends
- **THEN** the zone asks nothing
