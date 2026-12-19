## ADDED Requirements

### Requirement: A remote's secret mappings
A `[remotes.<name>]` table SHALL accept `secrets`, a table mapping variables to secret names, with the rules of the global `[secrets]` table (see `configuration`). Its mappings SHALL apply to every program started on that remote, over the global scope and under the profile's. Secrets SHALL be looked up on the machine running Brindle and reach the remote only as the program's environment. The remote SHALL need no secret store.

#### Scenario: Remote secret
- **WHEN** `[remotes.a8]` sets `secrets = { OPENAI_API_KEY = "openai-work" }`, and the user opens a tab of any profile on `a8`
- **THEN** the program on `a8` has `OPENAI_API_KEY` set to `openai-work`'s value

#### Scenario: Profile over remote
- **WHEN** `[remotes.a8]` maps `OPENAI_API_KEY` to `openai-work`, and the profile `home` on `a8` maps it to `openai-personal`
- **THEN** a tab of `home` gets `openai-personal`'s value

#### Scenario: Remote without a store
- **WHEN** `a8` runs no Secret Service, and a profile on `a8` maps a secret the store on Brindle's machine holds
- **THEN** the program on `a8` gets the value
