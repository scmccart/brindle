# Spec Delta

## ADDED Requirements

### Requirement: Scroll debug step
Brindle SHALL support a repeatable `--scroll <POS>:<DX>,<DY>` debug step that moves the pointer to POS, in either of the pointer steps' forms, and sends one scroll of DX,DY there through the window's own input dispatch, as a real wheel's event arrives, with a frame drawn before each event. It SHALL NOT use synthetic OS-level input. A POS that finds nothing to scroll SHALL be a pointer-step miss.

#### Scenario: Scrolling a conversation up
- **WHEN** an agent zone's conversation is longer than the zone and at its end, and Brindle runs with `--scroll @entry:2:0,-600 --dump-screen-after 3`
- **THEN** the dump's `--- conversation` line reads `at=away`

#### Scenario: Scrolling a terminal's scrollback
- **WHEN** a shell has printed more lines than the screen holds, and Brindle runs with `--scroll 0,0:0,-200 --dump-screen-after 3`
- **THEN** the dump's screen shows earlier lines than the last ones printed
