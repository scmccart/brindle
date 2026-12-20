## ADDED Requirements

### Requirement: The settings tab is not restored
The recorded session SHALL NOT include the settings tab. The next launch SHALL restore the other tabs in their order, and a session whose only tab was the settings tab SHALL restore as a session with no tabs does.

#### Scenario: Restart with settings open
- **WHEN** the window has the tabs `Shell`, Settings and `Work`, and the user quits and starts Brindle again
- **THEN** the window restores `Shell` and `Work`, and no settings tab
