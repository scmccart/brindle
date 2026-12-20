# Proposal

**Depends on:** nothing unbuilt.
**Next:** `env-secrets` builds its Secrets section and its mapping fields in the settings this change moves.

## Why

The settings dialog is a modal overlay with six sections (Profiles, Remotes, Theme, Fonts, Clipboard, Usage). The profile and remote editors already fill it, and `env-secrets` adds a Secrets section plus a mapping field in each of those editors. The overlay also blocks the window while it is open: you can't look at a terminal while editing the profile it runs, and opening a palette cancels it.

## What Changes

- **Settings open in a tab of their own kind, not an overlay.** ctrl-shift-,, "Open Settings" and the profile menu's "Settings" item focus the window's settings tab, or open one. A window has at most one.
- **The overlay rule shrinks.** "At most one overlay" covers palettes only. A palette opens over the settings tab like over any tab.
- **The sections, editors and live previews keep their behaviour.** Theme and font previews still apply at once to the window's tabs that follow them, and Apply, Save, New, Delete and the confirmations work as they do now.
- **Only closing the tab closes settings.** Save and Apply keep it open, escape steps back inside a section but never closes it, and closing the tab drops unsaved edits and ends previews, as the dialog's close button does today.
- **Not restored.** The settings tab is left out of the recorded session.
- **Debug hooks and dumps** report the settings tab where they report the dialog today.

## Capabilities

### Modified Capabilities
- `settings-dialog`: how settings open and close, and the overlay rule.
- `tabs`: a tab that holds settings.
- `command-line`: the dump's report of the settings tab.
- `session-restore`: the settings tab isn't recorded.
- `profiles`: the profile menu's "Settings" item opens the settings tab, which adds a tab, and closing it returns focus to the tab it came from.
- `accessibility`: the settings tab is the window's tab panel named `Settings`, not a dialog.

## Impact

- `src/settings_dialog/` and its owner in `src/workspace/` (the overlay becomes a tab or zone), the overlay rule shared with `src/picker.rs` and the palettes, the tab strip, `src/actions.rs` (Open Settings), the debug hooks' dump, the settings view tests and their e2e cases, `docs/code-map.md` (`settings.rs`, the settings dialog entry).
