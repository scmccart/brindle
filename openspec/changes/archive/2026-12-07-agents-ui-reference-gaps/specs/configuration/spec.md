# Spec Delta

## MODIFIED Requirements

### Requirement: Invalid config falls back to defaults
Unknown keys, wrong types and malformed TOML SHALL be reported. Brindle SHALL still start, using the defaults, and show a banner (the window's config line) describing the error until the config is fixed. Out-of-range font sizes and line heights SHALL be clamped. Where Brindle uses something other than what a valid file says (a clamped value, an unknown theme, a rejected keybinding, a removed key it ignores), the window's config line SHALL name each one and what was used instead, until the file is fixed.

#### Scenario: Typo in a key
- **WHEN** the config contains `fontsize = 3`
- **THEN** Brindle starts with defaults and shows a config error banner naming the problem

#### Scenario: Font size out of range
- **WHEN** the config sets `font.size = 200` and is saved while Brindle runs
- **THEN** the terminals use size 96, and the config line says `font.size` 200 is out of range and 96 is used

#### Scenario: Fixed
- **WHEN** the config line names a clamped `font.size`, and the user sets `font.size = 14` and saves
- **THEN** the config line goes away

#### Scenario: Removed tool detail keys
- **WHEN** the config sets `tool_details = "open"` and `tool_details_when_done = "open"` under `[agent]`
- **THEN** Brindle loads the rest of the config with no error banner, its config line names `agent.tool_details` and `agent.tool_details_when_done` as removed and ignored, saying a tool call's detail now opens in a sheet, and no tool call opens on its own

## REMOVED Requirements

### Requirement: Agent tool detail settings
**Reason**: Tool call details open in the zone's sheet on a press or from the keyboard, never inline, so there is nothing for `tool_details` and `tool_details_when_done` to open (OpenSpec change `agents-ui-reference-gaps`, decision 5).
**Migration**: Delete both keys from `[agent]`; until then they are ignored and named on the config line. Use a press on a tool call's line, or Previous Tool Call and Next Tool Call, to read a call's detail.
