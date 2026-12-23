## ADDED Requirements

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
