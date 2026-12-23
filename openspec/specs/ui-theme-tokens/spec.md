# ui-theme-tokens Specification

## Purpose
Makes Brindle's interface components take their colours from the active terminal theme, so dialogs, palettes and chrome match the terminal and follow every theme change the terminal does.

## Requirements

### Requirement: Component tokens derive from the terminal theme
The interface component token set SHALL be derived from the window's default terminal theme: its background and foreground become the token background and foreground, its accent becomes primary and ring, and its red becomes destructive. Borders, muted and accent surfaces SHALL be mixes of the theme's background and foreground. A dark or light token set SHALL be chosen from the theme's background.

#### Scenario: Accent follows the theme
- **WHEN** the window's default theme has accent `#7aa2f7`
- **THEN** the primary and ring token colours are `#7aa2f7`

#### Scenario: Dark hint
- **WHEN** the default theme's background is dark
- **THEN** the token set is marked dark

### Requirement: Tokens follow theme changes
The active token set SHALL be rebuilt at startup, when the config is reloaded, and while the settings dialog previews a theme, so open components redraw in the new theme without a restart. Cancelling a preview SHALL restore the tokens of the theme from before it.

#### Scenario: Live preview re-themes dialogs
- **WHEN** the user moves the theme selection from `brindle-dark` to a light theme in the settings dialog
- **THEN** the dialog's own controls and every other component redraw with tokens from that theme at once

#### Scenario: Config reload
- **WHEN** the config file's `theme` changes while Brindle runs
- **THEN** component colours change to the new theme without other action

### Requirement: Chrome ignores per-tab themes
The window's token set SHALL come from the global (window default) theme only. A profile that sets its own theme SHALL change its terminal, and its agent zones' token set, not the window's token set.

#### Scenario: Profile theme tab active
- **WHEN** the active tab's profile sets `theme = "gruvbox-dark"` and the global theme is `tokyo-night`
- **THEN** component tokens stay derived from `tokyo-night`

#### Scenario: Agent profile theme
- **WHEN** the active tab is an agent tab whose profile sets `theme = "gruvbox-dark"` and the global theme is `tokyo-night`
- **THEN** the tab strip, the find bar and every overlay outside the agent zone are drawn with `tokyo-night`'s tokens, and the agent zone with the zone token set of `gruvbox-dark`

### Requirement: Legible token pairs
For every built-in theme, in both its window token set and its zone token set, the foreground on background, muted foreground on background, primary foreground on primary, destructive foreground on destructive, foreground on muted, link on card, link on background and muted foreground on card pairs SHALL each reach a contrast ratio of at least 4.5:1 (3:1 for muted foreground on background and on card). The card foreground on the destructive tint (the card with the destructive colour laid over it at the tint's strength) SHALL reach 4.5:1, and the destructive colour on that tint 3:1.

#### Scenario: Every built-in theme
- **WHEN** tokens are derived from each built-in theme
- **THEN** every listed pair meets its minimum contrast

#### Scenario: Every built-in theme's zone set
- **WHEN** zone tokens are derived from each built-in theme
- **THEN** every listed pair meets its minimum contrast

#### Scenario: A pending permission's text
- **WHEN** a pending permission row is drawn in any built-in theme
- **THEN** its title on the tinted background reaches 4.5:1, and its warning icon and border 3:1

### Requirement: Window chrome uses the tokens
The tab strip, the find bar, the window border and the drag preview of a tab SHALL take their colours from the active token set: background, border, foreground, muted foreground, accent and primary. They SHALL NOT follow any tab's profile theme. The exceptions SHALL be each tab's face in the strip, active or not, drawn in that tab's terminal colours as the `tabs` capability specifies, each zone's card and header bar, drawn in that zone's terminal colours as the `zones` capability specifies, with the card's border derived from them, and each agent zone's contents and header buttons, drawn in that zone's token set as the `agent-zones` capability specifies. The ring colour and the program status colours SHALL stay those of the tokens and the global theme.

#### Scenario: Profile theme tab active
- **WHEN** the active tab's profile sets `theme = "gruvbox-dark"` and the global theme is `tokyo-night`
- **THEN** the strip's own background, the new-tab and profile buttons and the find bar are drawn with the tokens of `tokyo-night`, and the active tab's face and its zones' headers are drawn in `gruvbox-dark`'s background and foreground

#### Scenario: Background tab with its own theme
- **WHEN** a background tab's profile sets `theme = "gruvbox-dark"` and the global theme is `tokyo-night`
- **THEN** that tab's face is drawn on `gruvbox-dark`'s background with its foreground at 60% opacity, and the other tabs' faces are unaffected

#### Scenario: Zone ring stays on the tokens
- **WHEN** a zone with its own theme shows the active ring
- **THEN** the ring is drawn in the ring token of the global theme

#### Scenario: Theme preview
- **WHEN** the settings dialog previews another theme
- **THEN** the strip and window border redraw in the previewed theme's tokens

### Requirement: Status colours follow the global theme
The program status dots on tabs and zone headers SHALL use the global theme's ANSI colours (yellow for blocked, red for error, green for done) and the muted foreground for working, whatever the active tab's profile theme is.

#### Scenario: Blocked tab with another theme
- **WHEN** a background tab with its own theme shows a blocked program
- **THEN** its dot is the global theme's yellow

### Requirement: A link colour
The token set SHALL have a link colour: the theme's accent, pushed towards black or white only as far as it takes to reach 4.5:1 on the card colour.

#### Scenario: Accent already legible
- **WHEN** the window's default theme is `brindle-dark`, whose accent `#e6a756` reads at more than 4.5:1 on its card
- **THEN** the link colour is `#e6a756`

#### Scenario: Accent too light
- **WHEN** the window's default theme is `brindle-light`, whose accent `#b56a12` reads at under 4.5:1 on its card
- **THEN** the link colour is a darker mix of `#b56a12` that reads at 4.5:1 or more on the card

### Requirement: Zone token sets
A theme SHALL also give a zone token set, derived as its window token set is but over the theme's own background: its background token SHALL be the theme's background, and its card, muted, accent and border colours mixes of that background and the theme's foreground. Its primary, ring and link SHALL come from the theme's accent and its destructive from the theme's red, as in the window set.

#### Scenario: Background is the theme's
- **WHEN** zone tokens are derived from a theme whose background is `#282020`
- **THEN** the zone set's background token is `#282020`, while the window set's is that background mixed towards black

#### Scenario: Accent carries over
- **WHEN** zone tokens are derived from a theme whose accent is `#7aa2f7`
- **THEN** the zone set's primary and ring are `#7aa2f7`

### Requirement: Diff colours
A theme's window and zone token sets SHALL each include a background colour for added lines and one for removed lines: that set's muted colour mixed towards the theme's green, and towards its red, only as far as keeps the set's foreground at a contrast of at least 4.5:1 on it. Both SHALL follow a theme change, and an agent zone SHALL draw its diffs in its zone set's. The built-in neutral token sets SHALL carry a green and a red tint that meet the same contrast.

#### Scenario: Every built-in theme
- **WHEN** the window and zone tokens are derived from each built-in theme
- **THEN** the foreground on the added colour and on the removed colour each has a contrast of at least 4.5:1, in both sets

#### Scenario: Distinct from the muted colour
- **WHEN** the tokens are derived from each built-in theme
- **THEN** the added colour, the removed colour and the muted colour are three different colours

#### Scenario: Theme change
- **WHEN** the theme changes from a dark to a light built-in
- **THEN** an open diff's added and removed lines take the new theme's colours

#### Scenario: A profile theme unlike the window's
- **WHEN** an agent profile sets a dark theme while the global theme is light, and its zone shows a diff
- **THEN** the diff's added and removed lines are drawn in the dark theme's zone token set's colours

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

### Requirement: Code token colours
A token set derived from a terminal theme, the window's and each agent zone's, SHALL carry a colour for each of the seven code token roles, taken from that theme's ANSI palette and kept at 4.5:1 or more against every background a code line can have in that set: the code block's own (over the card, the window's background and a pending permission's tint, whichever it sits on), the muted colour of an added line and the destructive tint of a removed line.

#### Scenario: Keywords from the theme's red
- **WHEN** the zone token set of `gruvbox-dark` is derived
- **THEN** its keyword colour is `gruvbox-dark`'s red, pushed only as far as legibility needs

#### Scenario: Every built-in theme
- **WHEN** the window and zone token sets of each built-in theme are checked
- **THEN** each of the seven code colours has at least 4.5:1 contrast against that set's code block backgrounds, its muted colour and its destructive tint

### Requirement: Code colours follow the theme
The code colours SHALL follow every theme change the other tokens follow (startup, config reload, the settings dialog's preview and its cancel), and an agent zone whose profile sets a theme SHALL draw its code in that theme's zone token set.

#### Scenario: Preview
- **WHEN** an agent zone shows a highlighted code block and the user previews another theme in the settings dialog
- **THEN** the block's code colours change to those of the previewed theme's token set, and back when the preview is cancelled

#### Scenario: A profile's theme
- **WHEN** an agent tab's profile sets `theme = "gruvbox-dark"` and the global theme is `brindle-light`
- **THEN** the zone's highlighted code is drawn in the code colours of `gruvbox-dark`'s zone token set
