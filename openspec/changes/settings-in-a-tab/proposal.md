# Proposal

**Depends on:** nothing unbuilt.
**Next:** `env-secrets` builds its Secrets section and its mapping fields in the settings this change moves.

**Status: proposal stage (2026-12-19).** Found while exploring `env-secrets`. This change has no design, specs or tasks yet.

## Why

The settings dialog is a modal overlay with six sections (Profiles, Remotes, Theme, Fonts, Clipboard, Usage). The profile and remote editors already fill it, and `env-secrets` adds a Secrets section plus a mapping field in each of those editors. The overlay also blocks the window while it is open: you can't look at a terminal while editing the profile it runs, and opening a palette cancels it.

## What Changes

- **Settings open in a tab, not an overlay.** ctrl-shift-,, "Open Settings" and the profile menu's "Settings" item focus the window's settings tab, or open one. A window has at most one.
- **The overlay rule shrinks.** "At most one overlay" covers palettes only. A palette opens over the settings tab like over any tab.
- **The sections, editors and live previews keep their behaviour.** Theme and font previews still apply at once to the window's tabs that follow them, and Apply, Save, New, Delete and the confirmations work as they do now.
- **Closing.** Closing the tab replaces closing the dialog. Unsaved editor changes are offered for saving or discarding, as the editors do now on cancel.
- **Debug hooks and dumps** report the settings tab where they report the dialog today.

## Open questions

1. **Tab or zone.** Is settings a whole tab of its own kind, or a zone kind you could split beside a terminal? A zone reuses the zone machinery (focus, splitting, the zone header) and lets you watch a profile's terminal while editing it, but it costs more and settles what a "settings zone" means in a tab of mixed zones.
2. **Session restore.** Does a settings tab come back after a restart, or is it left out of the recorded session?
3. **Escape.** Escape closes the dialog today. Does escape in the settings tab only leave an editor, or does it close the tab too?

## Capabilities

### Modified Capabilities
- `settings-dialog`: how settings open and close, and the overlay rule.
- `tabs`: a tab that holds settings.
- `command-line`: the dump's report of the settings tab.

## Impact

- `src/settings_dialog/` and its owner in `src/workspace/` (the overlay becomes a tab or zone), the overlay rule shared with `src/picker.rs` and the palettes, the tab strip, `src/actions.rs` (Open Settings), the debug hooks' dump, the settings view tests and their e2e cases, `docs/code-map.md` (`settings.rs`, the settings dialog entry).
