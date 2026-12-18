# Spec Delta

## ADDED Requirements

### Requirement: An inline remote table is named on the config line
A profile whose `remote` is an inline `{ … }` table SHALL NOT make the config invalid, and its keys SHALL NOT be read: the rest of the file SHALL load, and the window's config line SHALL name the profile, say its inline remote table is no longer read, and say to move it under `[remotes.<name>]` and name it with `remote = "<name>"`, until the file no longer has it. Brindle SHALL NOT rewrite the file on its own.

#### Scenario: An inline table
- **WHEN** profile `Work` sets `remote = { type = "ssh", host = "A8" }`
- **THEN** the other profiles and settings load, the config line says profile `Work`'s inline remote table is no longer read and to move it under `[remotes.<name>]`, and the file is unchanged

#### Scenario: Edited by hand
- **WHEN** the config line names `Work`'s inline remote table, and the user moves its keys to `[remotes.A8]`, sets `remote = "A8"` on `Work`, and saves the file
- **THEN** the config line no longer names `Work`

### Requirement: An unknown remote is named on the config line
A profile whose `remote` names no `[remotes.<name>]` table SHALL NOT make the config invalid: the rest of the file SHALL load, and the window's config line SHALL name the remote and the profile until the file is fixed.

#### Scenario: Misspelled remote
- **WHEN** profile `Lab` sets `remote = "lba"` and the config defines only `[remotes.lab]`
- **THEN** the other profiles and settings load, and the config line says remote `lba` of profile `Lab` isn't defined
