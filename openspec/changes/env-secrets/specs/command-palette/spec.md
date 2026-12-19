## ADDED Requirements

### Requirement: Unlock Secrets command
While secrets are locked, the command palette SHALL offer "Unlock Secrets", which asks for the unlock as a waiting start does. While secrets are unlocked or unavailable, or an unlock prompt is already showing, the palette SHALL NOT offer it.

#### Scenario: Offered while locked
- **WHEN** an unlock prompt was dismissed and the user opens the command palette and types "unlock"
- **THEN** "Unlock Secrets" is listed, and choosing it shows the unlock prompt

#### Scenario: Not offered while unlocked
- **WHEN** secrets are unlocked and the user types "unlock" in the command palette
- **THEN** "Unlock Secrets" is not listed
