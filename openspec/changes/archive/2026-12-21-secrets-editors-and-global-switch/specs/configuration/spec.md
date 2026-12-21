## ADDED Requirements

### Requirement: Global secrets
The config SHALL accept a top-level `global_secrets`, a list of secret names (see `secrets`), each given to every program Brindle starts as the variable of the same name. An entry that isn't a string, isn't a valid secret name, or isn't a valid variable name SHALL be a config error naming the entry. A name listed twice SHALL count once. The config SHALL hold no secret values.

#### Scenario: Global secret
- **WHEN** the config writes `global_secrets = ["GITHUB_TOKEN"]`, the store holds `GITHUB_TOKEN`, and the user opens any tab
- **THEN** the tab's program has `GITHUB_TOKEN` set to that secret's value

#### Scenario: Name that isn't a variable
- **WHEN** the config writes `global_secrets = ["openai-work"]`
- **THEN** the config line reports an error naming `openai-work` in `global_secrets`, saying a global secret's name must be a variable name

### Requirement: The old global mappings table is refused
A top-level `[secrets]` table SHALL be reported on the config line, saying global secrets are now listed in `global_secrets` under their own names. The rest of the config SHALL still load, and no mapping in the table SHALL apply.

#### Scenario: Old table
- **WHEN** the config writes `[secrets]` with `GITHUB_TOKEN = "github"`
- **THEN** the config line reports an error naming `[secrets]` and `global_secrets`, the profiles and settings load, and no program gets `GITHUB_TOKEN` from it

## MODIFIED Requirements

### Requirement: Secret mappings take precedence by scope
A program's environment SHALL be built from the global secrets, then its remote's `secrets`, then its profile's `env` and `secrets`, a later scope's variable replacing an earlier one's. A variable named in both `env` and `secrets` of one scope SHALL be a config error naming the scope and the variable.

#### Scenario: Profile wins
- **WHEN** `global_secrets` lists `OPENAI_API_KEY`, and the profile `home` maps `OPENAI_API_KEY` to `openai-personal`
- **THEN** a tab of `home` gets `openai-personal`'s value

#### Scenario: Plain value in a later scope wins
- **WHEN** `global_secrets` lists `MODEL_KEY`, and the profile `test` sets `env = { MODEL_KEY = "fake" }`
- **THEN** a tab of `test` has `MODEL_KEY=fake`, and no secret is looked up for it

#### Scenario: Both in one scope
- **WHEN** the profile `codex` sets `env = { OPENAI_API_KEY = "x" }` and `secrets = { OPENAI_API_KEY = "openai" }`
- **THEN** the config line reports an error naming `OPENAI_API_KEY` in the profile `codex`

## REMOVED Requirements

### Requirement: Global secret mappings
**Reason**: Global secrets now go to programs under their own names, so a global variable-to-secret table adds nothing (user feedback, 2026-12-21).
**Migration**: Name the secret after its variable (`brindle secret set GITHUB_TOKEN`) and list it in `global_secrets`, or move the mapping into a profile's or a remote's `secrets`.
