# Spec Delta

## MODIFIED Requirements

### Requirement: An agent zone shows its directory
An agent zone SHALL show the directory its agent works in, from its first frame and in every phase. A breadcrumb in a row directly above the prompt input SHALL show it as its first item, and the prompt input SHALL NOT show it. The home directory SHALL be written `~`. A path longer than 40 characters SHALL keep only its last two components after `…/`. A remote host SHALL be named first. The full path SHALL be the label's tooltip.

#### Scenario: A local directory
- **WHEN** the user opens a Claude zone in `/home/u/src/api`
- **THEN** the breadcrumb directly above the prompt input reads `~/src/api` as its only item, its tooltip reads `/home/u/src/api`, and the prompt input's bottom row holds no directory

#### Scenario: A remote, long directory
- **WHEN** the user opens `A8 Claude` in `/srv/projects/customer-portal/services/billing-api`
- **THEN** the label reads `A8:…/services/billing-api`

#### Scenario: Shown while starting
- **WHEN** the agent is still starting
- **THEN** the label already shows the directory

## ADDED Requirements

### Requirement: The directory is the breadcrumb's current item
While the zone shows its main conversation, the directory SHALL be the breadcrumb's current page: in the foreground colour, not a link, with no separator after it. The breadcrumb's row SHALL be present in every phase, directly above the prompt input and below the plans, the alert, the login row and the suggestion when they show, and SHALL NOT scroll with the conversation.

#### Scenario: The only item
- **WHEN** an agent zone shows its main conversation
- **THEN** the breadcrumb holds one item, the directory, drawn as the current page, with no separator and nothing to press

#### Scenario: Below a suggestion
- **WHEN** the agent predicts a prompt and its suggestion shows
- **THEN** the suggestion is above the breadcrumb's row, and the row is directly above the prompt input

#### Scenario: A long conversation
- **WHEN** the conversation is scrolled up by several pages
- **THEN** the breadcrumb is still directly above the prompt input, in the same place

### Requirement: The breadcrumb keeps the conversation's end in view
In a zone too narrow for the crumb, its text SHALL stay on one line and end in an ellipsis inside the row. When the breadcrumb's row changes height, a conversation following its end SHALL stay at its end, and one scrolled away SHALL keep the items it shows.

#### Scenario: Narrowed while following the end
- **WHEN** the conversation is at its end and the zone is narrowed until the crumb's label no longer fits
- **THEN** the breadcrumb's row is still one line, the crumb ends inside it, and the conversation's last item is still fully in view above the dock
