## ADDED Requirements

### Requirement: Background indicator setting
The config SHALL control, with `tray` in the `[server]` table, whether Brindle shows the indicator of background sessions described by `background-indicator` (`true`, the default) or not (`false`). Another value SHALL be reported as an invalid config is. A reload SHALL apply it: turning it off withdraws a shown indicator and ends its process, and turning it on starts one when local sessions run.

#### Scenario: Default
- **WHEN** the config sets no `[server]` table, and Brindle quits leaving a local session
- **THEN** the indicator shows the session

#### Scenario: Turned off
- **WHEN** the config sets `tray = false` under `[server]`, and Brindle quits leaving a local session
- **THEN** no indicator shows, and no indicator process runs

#### Scenario: Turned off while shown
- **WHEN** the indicator shows, and the user saves `tray = false` under `[server]`
- **THEN** within a few seconds the indicator is gone and its process has exited

#### Scenario: Turned on again
- **WHEN** Brindle runs with local tabs and `tray = false`, and the user saves `tray = true`
- **THEN** an indicator process runs, showing nothing while every session is attached

#### Scenario: A value that isn't a boolean
- **WHEN** the config sets `tray = "auto"` under `[server]`
- **THEN** Brindle starts with the defaults and its config line names `server.tray`
