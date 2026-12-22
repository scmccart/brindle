## MODIFIED Requirements

### Requirement: Keybinding overrides
`[keybindings]` SHALL map key combinations to named actions. User bindings SHALL take precedence over the defaults, and binding a key to `"none"` SHALL disable the default binding so the key reaches the program. A binding to an unknown action name, or with keys that can't be parsed, SHALL be ignored, and the window's config line SHALL name it and why. The set of bindable actions SHALL be listable.

A user binding SHALL act where the action's own default binding acts. For an action whose default key works anywhere in the window (such as `new_tab`, `next_tab`, and `toggle_sidebar`), the user's key SHALL work anywhere in the window too: in a terminal, an agent zone, and a settings tab. A key bound to `"none"` SHALL be disabled everywhere its default binding acts. A key that types text on its own (one with no ctrl, alt, or platform modifier, function keys aside) SHALL act only while a terminal has focus, so that it can still be typed in a text field.

#### Scenario: Free a key for the program
- **WHEN** the user binds `"ctrl-shift-t" = "none"`
- **THEN** pressing ctrl-shift-t no longer opens a tab and the key is sent to the program

#### Scenario: Unknown action
- **WHEN** the config binds `"ctrl-shift-y" = "split_zone_rihgt"`
- **THEN** every other binding works, and the config line says `ctrl-shift-y` is bound to an unknown action `split_zone_rihgt`

#### Scenario: A window-wide action's key outside a terminal
- **WHEN** the config binds `"ctrl-alt-n" = "new_tab"`, and the user presses ctrl-alt-n in the settings tab, and then again with focus in an agent zone's prompt
- **THEN** each press opens a new tab

#### Scenario: A window-wide key turned off
- **WHEN** the config binds `"ctrl-shift-b" = "none"` and the user presses ctrl-shift-b in the settings tab
- **THEN** the section list stays as it was

#### Scenario: A key that types text
- **WHEN** the config binds `"b" = "toggle_sidebar"` and the user types `b` in the settings tab's font size field or an agent zone's prompt
- **THEN** the `b` is typed and no sidebar toggles

#### Scenario: A terminal action's key
- **WHEN** the config binds `"ctrl-alt-c" = "copy"` and the user presses ctrl-alt-c in the settings tab
- **THEN** the terminal's copy doesn't run
