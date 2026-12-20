## ADDED Requirements

### Requirement: Settings tab element names
The settings tab's controls SHALL be named `settings-section:NAME` (a section by its name), `settings-row:NAME` (a list's row by the profile's or theme's name) and `settings-field:LABEL`, LABEL the word its `--- focus settings stop=` and `field=` print for that control, such as `Edit`, `Add option` or `option 1 remove`. `--dump-screen-after` SHALL print the `--- settings` line while the settings tab is the active tab.

#### Scenario: Closing the settings tab
- **WHEN** the settings tab shows a profile's editor, and Brindle runs with `--action close_tab --dump-screen-after 3`
- **THEN** the dump has no `--- settings` line, and the tab that was active before settings opened is active

#### Scenario: Another tab active
- **WHEN** the settings tab is open but a terminal tab is active, and Brindle runs with `--dump-screen-after 3`
- **THEN** the dump has no `--- settings` line

## REMOVED Requirements

### Requirement: Settings dialog element names
**Reason**: The settings dialog's close button is gone: settings close with their tab.
**Migration**: See "Settings tab element names". Use `--action close_tab` where `--click @settings-field:close` was used.
