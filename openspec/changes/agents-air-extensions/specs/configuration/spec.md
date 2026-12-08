## ADDED Requirements

### Requirement: Agent prompt suggestion setting
The `[agent]` table SHALL accept `prompt_suggestions`, a boolean, defaulting to `true`. At `false`, agent sessions started or continued after the setting takes effect SHALL ask their agent for no predicted prompts, and every agent zone SHALL show none, open zones included. Any other type SHALL be a config error, reported as every other config error is.

#### Scenario: Default
- **WHEN** the config has no `prompt_suggestions` key
- **THEN** Claude zones show the predicted prompt's button after a turn

#### Scenario: Codex's own switch follows a written value
- **WHEN** the config writes `[agent] prompt_suggestions = false` (or `true`), and Brindle starts a Codex agent whose profile's `env` doesn't set `CODEX_ACP_PROMPT_SUGGESTIONS`
- **THEN** the agent's environment holds `CODEX_ACP_PROMPT_SUGGESTIONS=false` (or `true`)

#### Scenario: Codex's own switch untouched when the key is absent
- **WHEN** the config has no `prompt_suggestions` key, and Brindle starts an agent
- **THEN** Brindle adds no `CODEX_ACP_PROMPT_SUGGESTIONS` to the agent's environment

#### Scenario: Turned off with a zone open
- **WHEN** the user sets `[agent] prompt_suggestions = false` while a Claude zone shows a predicted prompt, and the config reloads
- **THEN** the zone no longer shows its button, and the next Claude session Brindle starts asks for no predictions
