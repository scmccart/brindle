# Spec Delta

## ADDED Requirements

### Requirement: Usage section reads Copilot profiles' limits
The section's ask for fresh limits SHALL name each Copilot agent profile that targets the host, whether or not a zone of it is open. Each Copilot pool SHALL show its share used, its requests used of the entitlement and its reset, an unlimited one its requests used and `unlimited`, an unavailable one why; a failed read SHALL show why and when.

#### Scenario: Entitlements
- **WHEN** profile `Copilot`'s read holds `Chat` at 7 of 200 requests, 3.5% used, resetting on 2027-01-01, and `Completions` unlimited with 0 used
- **THEN** the section shows `Chat 3% · 7 / 200 requests · resets` with that date, and `Completions · 0 requests · unlimited`

#### Scenario: Token-based billing
- **WHEN** the read's `Premium requests` pool is unavailable with token-based billing
- **THEN** the section shows `Premium requests` as unavailable, billed by tokens
