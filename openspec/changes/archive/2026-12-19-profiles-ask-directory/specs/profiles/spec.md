# Spec Delta

## ADDED Requirements

### Requirement: A profile says whether it asks for its directory
A profile SHALL take an optional `ask_cwd`. With `ask_cwd = true`, every new zone of the profile opened from a window that has a tab, a tab or a split, SHALL first ask for its directory in the directory palette, even when the profile sets a `cwd`. With `ask_cwd = false`, no zone of the profile SHALL ask. Without it, an agent profile SHALL ask as `agent-zones` says and a terminal profile SHALL NOT ask.

#### Scenario: A terminal profile that asks
- **WHEN** the terminal profile `Project` sets `ask_cwd = true` and `cwd = "~/src"`, and the user opens it from the profile menu
- **THEN** the directory palette opens with `~/src  profile directory` highlighted, and no tab opens until a directory is chosen

#### Scenario: An agent profile that never asks
- **WHEN** the agent profile `Claude` sets `ask_cwd = false` and no `cwd`, and the user presses its ctrl-alt-N shortcut
- **THEN** no directory palette opens, and a tab opens whose agent session starts in its default directory

#### Scenario: Unset on a terminal profile
- **WHEN** the terminal profile `Shell` sets no `ask_cwd`, and the user opens it from the new-tab palette
- **THEN** no directory palette opens, as before
