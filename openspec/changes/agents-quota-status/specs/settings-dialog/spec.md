# Spec Delta

## ADDED Requirements

### Requirement: Usage section shows every pool of an agent's quota
For a profile whose last reported limits are the agent's quota, the section SHALL show, apart from the totals, every pool and every window in it, each with its share used and reset, and a pool without windows with its state and description. A model's pool SHALL read its label, and extra usage its amount of its limit.

#### Scenario: Every pool
- **WHEN** a Claude profile's quota holds pool `plan` with `PT5H` at 10 and `P7D` at 3, pool `seven_day_fable` with `P7D` at 12, and pool `extra_usage` unavailable with no meters and description `Disabled by your organization`
- **THEN** the section shows, under that profile, `5h 10%`, `Week 3%` and `Fable weekly 12%`, each with its reset, and `Extra usage` as unavailable with `Disabled by your organization`

#### Scenario: Another model's pool
- **WHEN** a Claude profile's quota, reported while the conversation's model was `haiku`, holds pool `seven_day_fable` at `usedPercent` 2.7
- **THEN** the section shows `Fable weekly 2%` with its reset

#### Scenario: An exhausted pool without windows
- **WHEN** a Codex profile's quota holds pool `codex`'s `P30D` meter at 17 and pool `credits`, labelled `Credits`, with state `exhausted` and no meters
- **THEN** the section shows `30d 17%` and `Credits` as exhausted, and nothing reads `limit reached`

### Requirement: Usage section marks old limits
A profile's limits reported more than 6 hours before SHALL be marked as old beside their report's time. Newer ones SHALL NOT.

#### Scenario: An old report
- **WHEN** a profile's limits were reported yesterday at 08:00 UTC
- **THEN** the section shows them as reported at that date and time, marked as old

#### Scenario: A recent report
- **WHEN** a profile's limits were reported 10 minutes ago
- **THEN** they show no old mark

### Requirement: Usage section asks for fresh limits
When shown, the section SHALL ask each listed host that takes the request for fresh limits beside its totals, showing meanwhile the limits the totals' answer holds, and SHALL replace a host's limits with its answer. It SHALL NOT ask a host that doesn't take the request, and SHALL NOT start an agent to read its limits.

#### Scenario: A fresh read
- **WHEN** this machine runs a Codex agent process whose limits the ledger holds at 16%, its account is now at 17%, and the user opens "Usage"
- **THEN** the section shows 16% at first, then 17% with the new report's time

#### Scenario: An older host
- **WHEN** a connected host's server doesn't take the request
- **THEN** the section shows the limits in that host's totals' answer, and asks it nothing more

#### Scenario: Leaving before the answer
- **WHEN** the section waits for a host's fresh limits and the user selects "Profiles"
- **THEN** the late answer changes nothing until "Usage" is selected again and asks anew
