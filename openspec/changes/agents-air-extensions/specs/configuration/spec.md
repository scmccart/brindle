## ADDED Requirements

### Requirement: Agent prompt suggestion setting
The `[agent]` table SHALL accept `prompt_suggestions`, a boolean, defaulting to `true`. At `false`, agent sessions started or continued after the setting takes effect SHALL ask their agent for no predicted prompts, and every agent zone SHALL show none, open zones included. Any other type SHALL be a config error, reported as every other config error is.

#### Scenario: Default
- **WHEN** the config has no `prompt_suggestions` key
- **THEN** Claude zones show the predicted prompt's button after a turn

#### Scenario: Turned off with a zone open
- **WHEN** the user sets `[agent] prompt_suggestions = false` while a Claude zone shows a predicted prompt, and the config reloads
- **THEN** the zone no longer shows its button, and the next Claude session Brindle starts asks for no predictions
