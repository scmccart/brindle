# Spec Delta

## ADDED Requirements

### Requirement: A remote's default directory in the remote editor
The remote editor SHALL show a "Default directory" field editing the remote's `cwd`, blank meaning the home directory. A value that is neither absolute nor starts with `~` SHALL be marked and SHALL block saving. Saving SHALL write `cwd` only when the field isn't blank.

#### Scenario: Set
- **WHEN** the user edits remote `A8`, types `/srv/app` as Default directory, and saves
- **THEN** `[remotes.A8]` has `cwd = "/srv/app"`

#### Scenario: Blank
- **WHEN** the user clears the Default directory of remote `A8` and saves
- **THEN** `[remotes.A8]` has no `cwd`

#### Scenario: Relative
- **WHEN** the user types `src` as Default directory
- **THEN** the field is marked invalid, saying it must start with `/` or `~`, and Save is unavailable
