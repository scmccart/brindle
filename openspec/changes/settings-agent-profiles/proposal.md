# Proposal

**Depends on:** `agents-profiles` (agent profiles, which the settings dialog lists but doesn't edit) and `agents-option-defaults` (an agent profile's `options`).
**Next:** nothing depends on it.

**Status: proposal stage.** This change has no design, specs or tasks yet. `agents-option-defaults` left it out (its design decision 9).

## Why

The settings dialog edits terminal profiles but only lists agent profiles, with their Edit and Duplicate buttons disabled. An agent profile's command, arguments, environment and now its starting options can only be changed in the config file.

## What Changes

- The settings dialog edits agent profiles: command, arguments, directory, environment, theme, font size, remote target and starting options.

Open questions, to answer before a design:
1. **Starting options:** free key and value fields, or the options a running agent of the profile offers, read from a session.
2. **Validation:** the config's checks for an agent profile (a command, the `options` bounds) shown inline.
3. **Creating one:** a new agent profile from the dialog, and from which template.

## Capabilities

### Modified Capabilities
- `settings-dialog`, `profiles`.

## Impact

- `src/settings_dialog/`, `src/config_edit.rs`.
