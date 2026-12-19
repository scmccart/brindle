# Spec Delta

## MODIFIED Requirements

### Requirement: Working directory inheritance
A new tab whose profile sets no working directory SHALL start in the working directory of the active tab's active terminal's foreground process. On Windows, where another process's working directory can't be read, it SHALL start in the directory the active tab's active terminal last reported, as defined under "Working directory reports" in `shell-integration`, if that directory exists. Otherwise it SHALL start in its remote's default directory, if it has one, else in the home directory.

#### Scenario: New tab in same directory
- **WHEN** the active tab's active zone is in `~/src/brindle` and the user opens a new tab
- **THEN** the new shell starts in `~/src/brindle`

#### Scenario: New tab follows the focused zone
- **WHEN** a local tab has two zones in `/tmp/a` and `/tmp/b`, the second zone is focused, and the user opens a new tab with a profile that sets no directory
- **THEN** the new tab's shell starts in `/tmp/b`

#### Scenario: Reported directory on Windows
- **WHEN** the active tab's PowerShell, with Brindle's integration script loaded, has changed to `C:\src` and the user opens a new tab with a profile that sets no directory
- **THEN** the new shell starts in `C:\src`

#### Scenario: Nothing reported on Windows
- **WHEN** the active tab runs `cmd.exe`, which reports no directory, and the user opens a new tab with a profile that sets no directory
- **THEN** the new shell starts in the user's home directory

#### Scenario: Another host with a default directory
- **WHEN** the active zone is local and the user opens a profile on remote `A8`, which sets `cwd = "/srv/app"`, and the profile sets none
- **THEN** the new shell starts in `/srv/app` on `A8`

## ADDED Requirements

### Requirement: A profile directory that is gone
A local zone whose profile's `cwd` is not a directory when the zone starts SHALL start in the home directory, not in the terminal server's own directory.

#### Scenario: Removed directory
- **WHEN** the local profile `Work` sets `cwd = "~/src/old"`, `~/src/old` has been removed, and the user opens `Work` and runs `pwd`
- **THEN** it prints the home directory
