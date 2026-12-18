# Spec Delta

## ADDED Requirements

### Requirement: A split onto a remote with a default directory
Where "New zone profile and working directory" starts a split's new zone in the home directory on its host, a zone whose remote sets a `cwd` SHALL start in that directory instead.

#### Scenario: A remote split of a local zone with a default directory
- **WHEN** a local shell is in `/home/u/src`, and the user splits it with the terminal profile `A8 shell`, which sets no `cwd`, on remote `A8` with `cwd = "/srv/app"`
- **THEN** the new zone runs on `A8` in `/srv/app`, and `/home/u/src` isn't sent
