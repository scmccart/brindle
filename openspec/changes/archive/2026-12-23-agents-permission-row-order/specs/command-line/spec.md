## ADDED Requirements

### Requirement: A request that lost something in the dump
When all that a pending permission request's row says is that something of it is missing, its line in the dump SHALL have `details=incomplete`. When the row shows a tool call that can't be read as it was sent, the line SHALL have `details=unread`.

#### Scenario: A call that isn't held
- **WHEN** a pending permission names a tool call that the zone doesn't hold, and the dump is taken
- **THEN** its line has `details=incomplete`, and not `details=none`
