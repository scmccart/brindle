## MODIFIED Requirements

### Requirement: Zone header menu
Right-clicking a zone's header bar SHALL focus that zone and open a menu beside the pointer listing Split Right With Profile…, Split Down With Profile… and Close Zone, each running the action of the same name on that zone and showing its shortcut when it has one. Split items SHALL be disabled where the zone is too small to split.

#### Scenario: Split from the menu
- **WHEN** the user right-clicks the unfocused zone's header, selects Split Down With Profile…, and chooses a terminal profile
- **THEN** that zone gains focus and is split with a new terminal zone below it

#### Scenario: Too small to split
- **WHEN** a zone is at the minimum size for splitting and the user opens its header menu
- **THEN** the split items are disabled and Close Zone is enabled

#### Scenario: Keyboard path
- **WHEN** the config binds a key to `open_zone_menu`
- **THEN** the key opens the active zone's header menu beside the header

#### Scenario: Agent tab without its agent profile
- **WHEN** an agent zone's profile has been deleted from the config, which still has the agent profile `Other`, and the user presses the zone's header button that splits right
- **THEN** an agent zone of `Other` opens beside it

#### Scenario: No agent profile
- **WHEN** the config has no agent profile and the user opens a zone header's menu
- **THEN** both split items and Close Zone are enabled, and no item splits with an agent only
