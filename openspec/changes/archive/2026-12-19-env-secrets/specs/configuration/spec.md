## ADDED Requirements

### Requirement: Global secret mappings
The config SHALL accept a top-level `[secrets]` table that maps environment variable names to secret names (see `secrets`), for every program Brindle starts. A value that isn't a string, or that isn't a valid secret name, SHALL be a config error naming the variable. A variable name that is empty or holds `=` or a NUL SHALL be a config error. The config SHALL hold no secret values.

#### Scenario: Global mapping
- **WHEN** the config writes `[secrets]` with `GITHUB_TOKEN = "github"`, the store holds `github`, and the user opens any tab
- **THEN** the tab's program has `GITHUB_TOKEN` set to `github`'s value

#### Scenario: Value instead of a name
- **WHEN** the config writes `[secrets]` with `GITHUB_TOKEN = { value = "ghp_1" }`
- **THEN** the config line reports an error naming `GITHUB_TOKEN` in `[secrets]`

### Requirement: Secret mappings take precedence by scope
A program's environment SHALL be built from the global `[secrets]`, then its remote's `secrets`, then its profile's `env` and `secrets`, a later scope's variable replacing an earlier one's. A variable named in both `env` and `secrets` of one scope SHALL be a config error naming the scope and the variable.

#### Scenario: Profile wins
- **WHEN** `[secrets]` maps `OPENAI_API_KEY` to `openai-work`, and the profile `home` maps it to `openai-personal`
- **THEN** a tab of `home` gets `openai-personal`'s value

#### Scenario: Plain value in a later scope wins
- **WHEN** `[secrets]` maps `MODEL_KEY` to `model`, and the profile `test` sets `env = { MODEL_KEY = "fake" }`
- **THEN** a tab of `test` has `MODEL_KEY=fake`, and no secret is looked up for it

#### Scenario: Both in one scope
- **WHEN** the profile `codex` sets `env = { OPENAI_API_KEY = "x" }` and `secrets = { OPENAI_API_KEY = "openai" }`
- **THEN** the config line reports an error naming `OPENAI_API_KEY` in the profile `codex`
