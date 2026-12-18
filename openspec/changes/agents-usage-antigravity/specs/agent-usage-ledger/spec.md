# Spec Delta

## ADDED Requirements

### Requirement: A fresh limits read reaches Antigravity profiles
A client's ask for fresh limits SHALL be able to name a session, or agent profiles with their program and environment, and the server SHALL read Antigravity's limits for each named Antigravity profile, running or not, keeping the read in the ledger as that profile's limits. A read that failed SHALL be answered with its reason and time beside the profile's last kept limits.

#### Scenario: A profile with no zone
- **WHEN** no Antigravity agent runs on the host and the client asks for fresh limits naming profile `Antigravity` with program `agy`
- **THEN** the answer holds that profile's limits as `agy usage` read them

#### Scenario: A failed read
- **WHEN** the profile's read exits with 1
- **THEN** the answer holds the profile's last kept limits and says the read failed, why, and when
