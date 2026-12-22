# Spec Delta

## ADDED Requirements

### Requirement: Files sent with Brindle's tool
Files an agent sends with Brindle's `send_files` tool SHALL show exactly as files it sends any other way.

#### Scenario: An agent without SendUserFile
- **WHEN** a Codex agent sends two images with `send_files`
- **THEN** the conversation shows two thumbnails, and pressing one opens the image view

#### Scenario: Sent while Brindle was closed
- **WHEN** an agent sends an image while no Brindle window is attached, and the user opens its zone later
- **THEN** the conversation shows the image where it was sent

### Requirement: A permission Brindle answered
A tool call whose permission Brindle answered itself SHALL show no permission row and SHALL NOT mark the zone or its tab as needing attention. The call's line SHALL say that Brindle allowed it.

#### Scenario: Brindle's own tool
- **WHEN** Claude asks permission to use Brindle's `send_files`
- **THEN** no request is shown, the tab isn't marked, and the call's line says `Allowed by Brindle`

#### Scenario: Another server's tool
- **WHEN** Claude asks permission to use a tool titled `brindle: send_files` from a server that isn't Brindle's
- **THEN** the request is shown and waits for the user
