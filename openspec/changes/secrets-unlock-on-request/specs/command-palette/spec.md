## MODIFIED Requirements

### Requirement: Unlock Secrets command
The command palette SHALL offer "Unlock Secrets", which shows the unlock prompt, while secrets are locked and the store holds a Brindle secret. It SHALL also offer it while secrets are unavailable for a reason that can pass; choosing it then checks for the store without a prompt, and prompts only if the store is locked and holds a Brindle secret. It SHALL NOT offer it while secrets are unlocked, the store holds none, the platform has no store, or a prompt shows.

#### Scenario: Offered while the provider is missing
- **WHEN** secrets are unavailable because no Secret Service provider ran, and the user types "unlock" in the command palette
- **THEN** "Unlock Secrets" is listed. Choosing it checks for the store again, and shows its unlock prompt only if the store is there, locked, and holds a Brindle secret

#### Scenario: Offered while locked
- **WHEN** the store holds a Brindle secret, an unlock prompt was dismissed, and the user opens the command palette and types "unlock"
- **THEN** "Unlock Secrets" is listed, and choosing it shows the unlock prompt

#### Scenario: Not offered while unlocked
- **WHEN** secrets are unlocked and the user types "unlock" in the command palette
- **THEN** "Unlock Secrets" is not listed

#### Scenario: Not offered with no secrets set
- **WHEN** the store is locked and holds no Brindle secret, and the user types "unlock" in the command palette
- **THEN** "Unlock Secrets" is not listed
