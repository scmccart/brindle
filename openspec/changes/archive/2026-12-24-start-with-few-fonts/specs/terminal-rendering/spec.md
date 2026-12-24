# Spec Delta

## MODIFIED Requirements

### Requirement: Font selection
The terminal font SHALL be the first installed family from `font.family` that loads. If none is, a common monospace family SHALL be used, else another installed monospace family, else a proportional one, whichever loads. Missing glyphs SHALL fall back to symbol, emoji and CJK fonts. Ligatures SHALL be disabled.

#### Scenario: Preferred font missing
- **WHEN** `font.family = ["Nonexistent", "DejaVu Sans Mono"]`
- **THEN** text is drawn in DejaVu Sans Mono

#### Scenario: No monospace family installed
- **WHEN** the only installed family is Liberation Sans
- **THEN** terminals are drawn in Liberation Sans, and Brindle doesn't panic

#### Scenario: A monospace family of an unusual name
- **WHEN** the installed families are Lato and Fira Code, and `font.family` is empty
- **THEN** terminals are drawn in Fira Code
