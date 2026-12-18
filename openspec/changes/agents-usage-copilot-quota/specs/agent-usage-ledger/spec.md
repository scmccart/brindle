# Spec Delta

## ADDED Requirements

### Requirement: A fresh limits read reaches Copilot profiles
When a client's ask for fresh limits names a Copilot session, or a Copilot agent profile with its program and environment, the server SHALL read that profile's limits from Copilot's CLI, running or not, keeping the read in the ledger as the profile's limits, and answer a failed read with its reason and time beside the profile's last kept limits.

#### Scenario: A profile with no zone
- **WHEN** no Copilot agent runs on the host and the client asks for fresh limits naming profile `Copilot` with program `copilot`
- **THEN** the answer holds that profile's pools as `account.getQuota` gave them

#### Scenario: A failed read
- **WHEN** the profile's CLI refuses the connection
- **THEN** the answer holds the profile's last kept limits and says the read failed, why, and when
