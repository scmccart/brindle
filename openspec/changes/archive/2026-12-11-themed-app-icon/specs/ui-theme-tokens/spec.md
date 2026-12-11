## ADDED Requirements

### Requirement: The app icon's colours come from the global theme
Brindle's icon SHALL be drawn in colours derived from the theme the window's tokens come from, a previewed theme included: its tile from that theme's background and the chrome's background, its coat from the accent, each coat colour pushed towards black or white until it has 3:1 contrast against each tile colour, or as far as they go. The drawing SHALL stay the shipped one. When the derived colours are the ones brindle-dark gives, the icon SHALL be the shipped icon unchanged.

#### Scenario: Accent and background
- **WHEN** the global theme is `tokyo-night`
- **THEN** the icon's tile starts at `#1a1b26` and its coat's middle colour is `#7aa2f7`

#### Scenario: Light theme
- **WHEN** the global theme is `brindle-light`
- **THEN** the icon's tile is light, and every coat colour has at least 3:1 contrast against every tile colour

#### Scenario: Default theme
- **WHEN** the global theme is `brindle-dark`, or a custom theme whose background and accent are brindle-dark's
- **THEN** the icon is the shipped icon, the same picture the executable and the release archives carry

#### Scenario: Every built-in theme is legible
- **WHEN** the icon is derived for each built-in theme
- **THEN** each has every coat colour at 3:1 or more against every tile colour, and no two built-in themes give the same colours

### Requirement: The app icon ignores per-tab themes
A profile that sets its own theme SHALL NOT change the icon, as it doesn't change the window's tokens.

#### Scenario: Profile theme tab active
- **WHEN** the active tab's profile sets `theme = "gruvbox-dark"` and the global theme is `tokyo-night`
- **THEN** the icon stays in `tokyo-night`'s colours
