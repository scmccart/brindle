# Spec Delta

## MODIFIED Requirements

### Requirement: An agent zone shows its directory
An agent zone SHALL show the directory its agent works in, from its first frame and in every phase. A breadcrumb at the zone's top left, above the conversation, SHALL show it as its first item, and the prompt input SHALL NOT show it. The home directory SHALL be written `~`. A path longer than 40 characters SHALL keep only its last two components after `…/`. A remote host SHALL be named first. The full path SHALL be the label's tooltip.

#### Scenario: A local directory
- **WHEN** the user opens a Claude zone in `/home/u/src/api`
- **THEN** the breadcrumb at the zone's top left reads `~/src/api` as its only item, its tooltip reads `/home/u/src/api`, and the prompt input's bottom row holds no directory

#### Scenario: A remote, long directory
- **WHEN** the user opens `A8 Claude` in `/srv/projects/customer-portal/services/billing-api`
- **THEN** the label reads `A8:…/services/billing-api`

#### Scenario: Shown while starting
- **WHEN** the agent is still starting
- **THEN** the label already shows the directory

## ADDED Requirements

### Requirement: The directory is the breadcrumb's current item
While the zone shows its main conversation, the directory SHALL be the breadcrumb's current page: in the foreground colour, not a link, with no separator after it. The breadcrumb SHALL stay at the zone's top above the banner, the notes and the conversation, and SHALL NOT scroll with the conversation.

#### Scenario: The only item
- **WHEN** an agent zone shows its main conversation
- **THEN** the breadcrumb holds one item, the directory, drawn as the current page, with no separator and nothing to press

#### Scenario: A long conversation
- **WHEN** the conversation is scrolled up by several pages
- **THEN** the breadcrumb is still at the zone's top left, in the same place
