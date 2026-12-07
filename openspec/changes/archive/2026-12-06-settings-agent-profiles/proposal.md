# Proposal

**Depends on:** `agents-profiles` (agent profiles, which the settings dialog lists but doesn't edit), `agents-option-defaults` (an agent profile's `options`), `agents-client-terminals` (its `terminals`) and `agents-prompt-context` (a remote's `attachments_dir`), all implemented and archived.
**Next:** nothing depends on it. The proposal-only changes `agents-option-memory` and `agents-option-flags` are independent of it.

`agents-option-defaults` left this out (its design decision 9). The stub's three open questions are answered in design.md (decisions 3 to 5).

## Why

The settings dialog edits terminal profiles but only lists agent profiles, with Edit and Duplicate disabled and the note "Agent profiles are edited in the config file". An agent profile's command, arguments, environment, starting options and whether its agent may run commands can only be changed in the file, and a new agent profile can only be written there, where an agent profile without a command makes the whole config fall back to its defaults.

## What Changes

- **Edit and Duplicate work on agent profiles.** The profile editor shows an agent profile's fields: name, remote target, command (required), arguments, directory, environment, starting options, a "Run commands" switch (`terminals`), the remote's attachments directory (on a remote target), theme, font size and default.
- **New can make an agent profile:** the editor for a new profile has a Type field (`terminal` or `agent`). A saved profile's type is fixed. There are no built-in templates; Duplicate copies an existing agent profile.
- **Starting options are rows** of key and value fields with a remove button each and an "Add option" button, in shadcn's array-field pattern. Keys and values are typed, as the config takes them, not read from a running agent.
- **The config's own checks show inline:** a blank command, and the `options` bounds, plus a repeated key and an option with no value. Save is unavailable while any field is invalid, so a profile the dialog saves loads.
- **A save writes only what changed.** Settings left as they were stay in the file as written, form and comments included; a changed environment or options table changes entry by entry. A save onto a table whose type changed in the file since it was read is refused.
- **Open zones are never restarted by an edit.** Theme and font size preview and apply on the profile's agent zones as on its terminals, and a rename is followed. The rest reaches agents started afterwards: new zones and splits, a stopped zone's New conversation and Continue conversation; starting options reach new conversations only. The editor says so.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `settings-dialog`: editing, creating and duplicating agent profiles; the Type field; starting option rows; the agent settings; the agent checks in validation; a save that writes only what changed; previews on agent zones.
- `profiles`: what an edit of an agent profile does to its open zones.

## Impact

- **`brindle`**: `src/settings_dialog/profiles.rs` (the editor's model and view), `src/settings_dialog.rs` (focus stops, the dump's `field=`), `src/config_edit.rs` (the save: type, `options`, `terminals`, `attachments_dir`, changed keys only, the type check), `src/config.rs` (the `options` checks shared with the editor, a way to build an agent `Profile`).
- **Unchanged:** `brindle-ui` (Input, Select, Switch, Button and its icons exist), the terminal server, the wire, the session state and the config's keys; `Workspace::apply_config` and the zones' restyle already reach agent zones.
- **Tests:** unit tests in the three files; the e2e case `agent-settings-profiles` replaced by four `agent-settings-profile-*` cases.
- **Docs:** README.md's Profiles and Agent tabs, `docs/code-map.md`'s settings entry, CLAUDE.md's manual check for agent profiles in the dialog, and `docs/architecture/README.md`'s `railway R3` exception row, whose three `settings_dialog/profiles.rs` allows this change removes.
