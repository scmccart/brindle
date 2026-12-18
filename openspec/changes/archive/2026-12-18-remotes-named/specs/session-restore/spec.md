# Spec Delta

## MODIFIED Requirements

### Requirement: Remote endpoint identity
A recorded tab or zone on a remote SHALL store the remote's name. Restore SHALL reuse its recorded directories only when the current profile names the same remote. A recorded zone with a session SHALL be attached on its recorded remote, with that remote's current keys, whatever the profile now names; when no remote has that name, the zone SHALL say so and start nothing. A remote recorded by an earlier build as its target SHALL be read as none, the rest of the file kept.

#### Scenario: Remote's host changes
- **WHEN** a tab recorded `/srv/app` for profile `Remote` on remote `lab` without a session record, and `[remotes.lab]`'s host was changed from `old-host` to `new-host`
- **THEN** restore starts on `new-host` in `/srv/app`

#### Scenario: SSH profile changes host
- **WHEN** a tab recorded `/srv/old` for profile `Remote` on remote `lab` without a session record, and the profile now names remote `b9` and sets `cwd = "/home/new"`
- **THEN** restore starts on `b9` in `/home/new` and never sends `/srv/old`

#### Scenario: Existing local state
- **WHEN** an older state file has no endpoint identity and resolves to a local profile
- **THEN** its local directory is restored under the existing local-directory fallback rules

#### Scenario: Recorded session on the old host
- **WHEN** a zone of profile `Remote` recorded a session on remote `lab`, the profile now names `b9`, and the session is still detached on `lab`
- **THEN** after a launch the zone shows that session from `lab`

#### Scenario: Recorded remote renamed
- **WHEN** a zone recorded a session on remote `lab`, and `lab` was renamed to `lab2` before the launch
- **THEN** after the launch the zone says remote `lab` isn't defined in the config, nothing is started or attached, and the zone isn't recorded again

#### Scenario: Recorded by an earlier build
- **WHEN** the state file records a tab's remote as a target table, as builds before named remotes did
- **THEN** the file loads, and the tab restores as its profile says, its recorded directories not reused
