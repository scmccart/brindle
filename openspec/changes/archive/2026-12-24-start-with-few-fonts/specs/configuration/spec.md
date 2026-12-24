# Spec Delta

## MODIFIED Requirements

### Requirement: UI font fallback
When `ui_font.family` is empty or none of its families is installed, the chrome SHALL use the first family of the built-in list (Inter, Cantarell, Ubuntu Sans, Ubuntu, Noto Sans, DejaVu Sans, Liberation Sans, Segoe UI Variable Text, Segoe UI) that is installed and loads, else the first of IBM Plex Sans, Lilex, Helvetica, Adwaita Sans, and Arial that does, else a proportional family that does, else any. A family that can't draw text, such as an emoji or symbol font, SHALL NOT be chosen.

#### Scenario: Chosen UI font missing
- **WHEN** the config has `ui_font.family = ["Nonexistent"]`
- **THEN** the chrome uses the first installed family from the built-in list, and no error is shown

#### Scenario: None of the built-in list installed
- **WHEN** the installed families are Lato and DejaVu Sans Mono, and the config names no UI font
- **THEN** the chrome is drawn in Lato

#### Scenario: Script fonts beside a UI font
- **WHEN** the installed families are Abyssinica SIL, Adwaita Sans, and Noto Sans Arabic, and the config names no UI font
- **THEN** the chrome is drawn in Adwaita Sans

#### Scenario: Only a monospace family installed
- **WHEN** the only installed family is DejaVu Sans Mono
- **THEN** Brindle starts, and the chrome and the terminal are drawn in DejaVu Sans Mono

#### Scenario: A family that can't be used
- **WHEN** the config has `ui_font.family = ["Noto Color Emoji"]`, Noto Color Emoji and DejaVu Sans are installed, and GPUI can't load Noto Color Emoji
- **THEN** the chrome is drawn in DejaVu Sans, and no error is shown

#### Scenario: Unknown key in ui_font
- **WHEN** the config has `ui_font.size = 12`
- **THEN** Brindle starts with defaults and shows a config error banner naming the unknown key

## ADDED Requirements

### Requirement: Start with no usable font
When no installed family can be loaded as a text font, Brindle SHALL print one line on standard error that says so and names the packages that provide one (fonts-dejavu-core, dejavu-sans-fonts, ttf-dejavu), and SHALL exit with status 1 before it opens a window or starts a terminal server. It SHALL NOT panic.

#### Scenario: No fonts at all
- **WHEN** Brindle starts on a machine with no fonts installed
- **THEN** standard error has the one line, the exit status is 1, and no window opened, no terminal server started, and no panic was printed

#### Scenario: Only a font that can't draw text
- **WHEN** the only installed family is Noto Color Emoji
- **THEN** Brindle ends as with no fonts at all
