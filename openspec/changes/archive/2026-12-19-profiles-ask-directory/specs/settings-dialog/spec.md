# Spec Delta

## ADDED Requirements

### Requirement: Ask for directory in the profile editor
The profile editor SHALL show an "Ask for directory" choice of `default`, `always` and `never`, after the working directory, saying under it what `default` does for the profile's type. Saving SHALL write `ask_cwd = true` for `always`, `ask_cwd = false` for `never`, and no `ask_cwd` for `default`.

#### Scenario: Always
- **WHEN** the user sets Ask for directory to `always` on the terminal profile `Project` and saves
- **THEN** the `Project` table has `ask_cwd = true`

#### Scenario: Back to default
- **WHEN** a profile has `ask_cwd = false`, and the user sets Ask for directory to `default` and saves
- **THEN** the profile's table has no `ask_cwd`

#### Scenario: What default means
- **WHEN** the user edits an agent profile
- **THEN** the Ask for directory field says `default` asks when no working directory is set
