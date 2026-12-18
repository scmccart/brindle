# Spec Delta

## ADDED Requirements

### Requirement: A split of a profile that asks
A split whose new zone runs a profile with `ask_cwd = true` SHALL open the directory palette before splitting, with the split zone's directory, when it runs on the new zone's host, as its `active zone` row; escape SHALL leave the zone whole. A split of a profile with `ask_cwd = false` SHALL NOT ask, and a zone it can't give a directory SHALL start in its default directory.

#### Scenario: Split asks
- **WHEN** a local shell of `Project`, which sets `ask_cwd = true`, is in `~/src/api`, and the user runs Split Terminal Right
- **THEN** the directory palette opens with `~/src/api  active zone` highlighted, the zone isn't split yet, and enter splits it with a shell in `~/src/api`

#### Scenario: An agent split onto another host that never asks
- **WHEN** a local shell is in `~/src/brindle`, and the user splits it with the SSH agent profile `A8 Claude`, which sets no `cwd` and `ask_cwd = false`
- **THEN** no directory palette opens, and the new agent zone on `A8` starts in its default directory
