## MODIFIED Requirements

### Requirement: Settings from the profile menu
Choosing "Settings" in the profile menu SHALL open settings as its shortcut does: the window's settings tab, opened after the active tab when there is none and otherwise made active, with keyboard focus in it. When the settings tab closes while it was the active tab, keyboard focus SHALL return to the tab that was active before it opened, when that is still open.

#### Scenario: Open settings from the menu
- **WHEN** the user presses `⌄` and chooses "Settings"
- **THEN** the menu closes, the settings tab opens after the active tab on its first section with keyboard focus, and the window has one tab more than before

#### Scenario: Keyboard path to Settings
- **WHEN** the profile menu is open and the user presses end, then enter
- **THEN** the settings tab opens

#### Scenario: Focus comes back
- **WHEN** the user opens settings from the profile menu and then closes the settings tab
- **THEN** the tab that was active before is active again and keyboard focus is on its terminal, and escape in the settings tab's first list closed nothing
