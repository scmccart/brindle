## ADDED Requirements

### Requirement: Hidden notices in the dump
The screen dump of an agent zone SHALL list only the notices the zone draws. A drawn `detail` notice's line SHALL say `weight=detail`. When the zone hides one or more notices, the dump SHALL add one line `--- notices-hidden count=N`.

#### Scenario: One hidden
- **WHEN** an agent zone at `normal` holds one `detail` notice and one `normal` one, and its screen is dumped
- **THEN** the dump lists the `normal` notice and has the line `--- notices-hidden count=1`

#### Scenario: Shown with its weight
- **WHEN** the same zone is dumped after Toggle Detail Notices
- **THEN** the dump lists both notices, the `detail` one with `weight=detail`, and has no `notices-hidden` line
