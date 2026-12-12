# Spec Delta

## ADDED Requirements

### Requirement: Codex's limits in the zone
An agent zone whose conversation holds Codex's `rate_limits` SHALL show its `primary` and `secondary` windows as the account's limits, under the same rules as Claude's: the share is `used_percent` rounded down, the reset is `resets_at`, the window nearest its limit the one shown on the trigger. A window SHALL read `limit reached` once its share is 100% or more. Credits and the plan SHALL NOT show in the zone.

#### Scenario: Shown
- **WHEN** the conversation holds Codex's `rate_limits` with `primary` at 42 over 300 minutes resetting in 3 hours 20 minutes, and `secondary` at 81 over 10080 minutes resetting in 2 days 5 hours
- **THEN** the Context card shows `5h 42% · resets 3h`, then `Week 81% · resets 2d` (the agent's order, as Claude's), the weekly section in the warning colour and named as the nearest limit

#### Scenario: Reached
- **WHEN** `primary` is at 100 over 300 minutes resetting in 50 minutes
- **THEN** the card shows `5h limit reached · resets 50m` in the warning colour

#### Scenario: Only one window
- **WHEN** `secondary` is `null` and `primary` is at 20 over 300 minutes resetting in 4 hours
- **THEN** the card shows only `5h 20% · resets 4h`

#### Scenario: Unreadable
- **WHEN** Codex's `rate_limits` is `"busy"`
- **THEN** nothing about limits shows, and the usage shows as before

### Requirement: A limit window is named by its length
A limit window that says its length in minutes SHALL be named by it: `5h` for 300, `Week` for 10080, whole hours under a day as `Nh`, whole days as `Nd`, and otherwise by the name as sent. A window without a length SHALL keep the names Claude's windows have.

#### Scenario: Other lengths
- **WHEN** Codex's `primary` is over 60 minutes and its `secondary` over 43200 minutes
- **THEN** their sections read `1h …` and `30d …`

#### Scenario: An odd length
- **WHEN** Codex's `primary` is over 90 minutes
- **THEN** its section reads `primary …`
