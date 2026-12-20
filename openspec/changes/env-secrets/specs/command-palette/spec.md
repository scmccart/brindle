## ADDED Requirements

### Requirement: Unlock Secrets command
While secrets are locked, the command palette SHALL offer "Unlock Secrets", which asks for the unlock as a waiting start does. While secrets are unavailable for a reason that can pass (no Secret Service provider yet, Windows Hello not set up yet, a store failure), it SHALL offer it too, and choosing it checks for the store again. While secrets are unlocked, or unavailable because the platform has no store Brindle uses, or an unlock prompt is already showing, the palette SHALL NOT offer it.

#### Scenario: Offered while the provider is missing
- **WHEN** secrets are unavailable because no Secret Service provider ran, and the user types "unlock" in the command palette
- **THEN** "Unlock Secrets" is listed, and choosing it checks for the store again, showing its unlock prompt once it is there

#### Scenario: Offered while locked
- **WHEN** an unlock prompt was dismissed and the user opens the command palette and types "unlock"
- **THEN** "Unlock Secrets" is listed, and choosing it shows the unlock prompt

#### Scenario: Not offered while unlocked
- **WHEN** secrets are unlocked and the user types "unlock" in the command palette
- **THEN** "Unlock Secrets" is not listed
