# Spec Delta

## ADDED Requirements

### Requirement: Sidebar tokens derive from the set's own
A window or zone token set derived from a terminal theme SHALL give its sidebar colours from its own: the sidebar surface and foreground SHALL be its card and card foreground, the sidebar primary and accent (each with its foreground) its primary and accent, and the sidebar border and ring its border and ring. A previewed or reloaded theme SHALL change them with the rest of the set.

#### Scenario: Sidebar on the card
- **WHEN** the window's token set is derived from a theme whose accent is `#7aa2f7`
- **THEN** the set's sidebar colour equals its card colour, and its sidebar ring and sidebar primary are `#7aa2f7`

#### Scenario: Preview reaches the sidebar
- **WHEN** the settings tab previews `tokyo-night` and then the preview is cancelled
- **THEN** the settings tab's section list was drawn on `tokyo-night`'s derived sidebar colour during the preview, and on the active theme's again after it

### Requirement: Legible sidebar pairs
For every built-in theme, in both its window token set and its zone token set, the sidebar foreground on the sidebar colour, the sidebar accent foreground on the sidebar accent and the sidebar primary foreground on the sidebar primary SHALL each reach a contrast ratio of at least 4.5:1.

#### Scenario: Every built-in theme
- **WHEN** the legibility test derives the window and zone token sets of every built-in theme
- **THEN** each set's three sidebar pairs reach 4.5:1
