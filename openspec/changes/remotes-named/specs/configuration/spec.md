# Spec Delta

## ADDED Requirements

### Requirement: Inline remote tables are named on the config line
A profile whose `remote` is an inline table SHALL load and work as before, and the window's config line SHALL name the profile and suggest moving its remote to `[remotes]`, until the file no longer has it. Brindle SHALL NOT rewrite the file on its own to move it.

#### Scenario: An inline table
- **WHEN** profile `Work` sets `remote = { type = "ssh", host = "A8" }`
- **THEN** `Work`'s tabs run on `A8`, the config line says profile `Work`'s remote is an inline table and suggests moving it to `[remotes]`, and the file is unchanged

#### Scenario: Moved
- **WHEN** the config line names `Work`'s inline remote, and the user moves it to `[remotes.A8]` with the settings dialog
- **THEN** the config line no longer names `Work`

### Requirement: An unknown remote is named on the config line
A profile whose `remote` names no `[remotes.<name>]` table SHALL NOT make the config invalid: the rest of the file SHALL load, and the window's config line SHALL name the remote and the profile until the file is fixed.

#### Scenario: Misspelled remote
- **WHEN** profile `Lab` sets `remote = "lba"` and the config defines only `[remotes.lab]`
- **THEN** the other profiles and settings load, and the config line says remote `lba` of profile `Lab` isn't defined
