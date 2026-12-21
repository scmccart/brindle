## MODIFIED Requirements

### Requirement: A profile's secret mappings
A profile SHALL accept a `secrets` table mapping environment variable names to secret names (see `secrets`). A value that isn't a string, or that isn't a valid secret name, SHALL be a config error naming the variable, and so SHALL a variable name that is empty or holds `=` or a NUL. Its mappings SHALL apply to every program the profile starts, terminal or agent, local or remote, over the global and remote scopes. A changed `secrets` table SHALL apply to programs started afterwards, as a changed `env` does.

#### Scenario: Agent profile secret
- **WHEN** the agent profile `codex` sets `secrets = { OPENAI_API_KEY = "openai" }`, and the user opens an agent zone of it
- **THEN** the agent's environment has `OPENAI_API_KEY` set to `openai`'s value

#### Scenario: Changed mapping applies to new starts
- **WHEN** a tab of `codex` runs, and the user changes its profile's mapping to `openai-2` and opens a split
- **THEN** the split's program gets `openai-2`'s value, and the first program keeps its environment

#### Scenario: Value instead of a name
- **WHEN** the profile `codex` sets `secrets = { OPENAI_API_KEY = { value = "sk-1" } }`
- **THEN** the config line reports an error naming `OPENAI_API_KEY` in the profile `codex`
