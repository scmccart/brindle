## MODIFIED Requirements

### Requirement: Opening the settings dialog
ctrl-shift-,, the "Open Settings" command and the profile menu's "Settings" item SHALL open settings in a tab of their own, the settings tab, placed after the active tab and made active, with the Profiles section showing. Keyboard focus SHALL move into it. While the settings tab is open, these SHALL make it active and focus it, keeping its section, editor and edits; they SHALL NOT open a second one or close it.

#### Scenario: Open from the shortcut
- **WHEN** the user presses ctrl-shift-, in a tab
- **THEN** a "Settings" tab opens after it and is active, with the Profiles section showing

#### Scenario: Open from the command palette
- **WHEN** the user runs "Open Settings" from the command palette
- **THEN** the palette closes and the settings tab opens

#### Scenario: Open from the profile menu
- **WHEN** the user chooses "Settings" in the strip's `⌄` menu
- **THEN** the menu closes and the settings tab opens, with the Profiles section showing

#### Scenario: Open again focuses it
- **WHEN** the settings tab shows the profile editor with an unsaved rename, the user switches to a terminal tab, and presses ctrl-shift-,
- **THEN** the settings tab is active again with the profile editor and its rename, and the strip still has one settings tab

### Requirement: Apply and cancel
Apply (enter in the theme list, or the Apply button) SHALL save the selected theme as the global `theme` in the config and apply it to all tabs without waiting for the file watcher. The settings tab SHALL stay open. Cancel (escape in a list, or the Cancel button) SHALL restore every previewed tab to its theme and font size from before the preview, select the config's theme again, and leave the config file untouched by anything not already saved. The settings tab SHALL stay open.

#### Scenario: Apply
- **WHEN** the user selects `gruvbox-dark` and presses enter
- **THEN** the config's `theme` becomes `"gruvbox-dark"`, every tab shows `gruvbox-dark`, and the settings tab stays open on the theme list

#### Scenario: Cancel reverts
- **WHEN** the user previews `tokyo-night` and presses escape
- **THEN** every tab shows its previous theme again, the config's theme is selected, the config file is unchanged, and the settings tab stays open

#### Scenario: Close button reverts an editor's preview
- **WHEN** the theme editor has an unsaved background of `#000000` previewing on the tabs, and the user closes the settings tab
- **THEN** every tab shows its theme from before settings opened, and the config file is unchanged

#### Scenario: Stray click in a list
- **WHEN** the theme list is previewing `tokyo-night` and the user clicks a terminal tab's face
- **THEN** the terminal tab shows `tokyo-night`, and switching back shows the theme list still previewing it

#### Scenario: Stray click while editing
- **WHEN** the theme editor is open and the user clicks a terminal tab's face, then the settings tab's face
- **THEN** the theme editor is shown with the edits intact

#### Scenario: Stray click in the profile editor
- **WHEN** the profile editor is open and the user switches to another tab and back
- **THEN** the profile editor is shown with the edits intact

### Requirement: Save failures are shown
When a save, rename or delete cannot be written, the settings tab SHALL keep the user's edits and preview, and show the reason. This includes a config file that is not valid TOML and a write error.

#### Scenario: Malformed config file
- **WHEN** the config file has a TOML syntax error and the user presses Apply
- **THEN** the settings tab shows that the config file must be fixed first, and the file is unchanged

### Requirement: Keyboard and mouse use
The settings tab SHALL be fully operable from the keyboard:
- the theme list and the profile list are each a single Tab stop: while one has focus, up and down (also ctrl-p and ctrl-n) move its selection, home and end select its first and last entry, and enter does its list action. Up and down also open the menu of a focused choice field. They do nothing in an editor's text fields: tab moves between fields;
- alt-up and alt-down move the selected profile up or down in the profile list;
- tab and shift-tab move keyboard focus through the settings tab's controls (the section list; then the section's list, or an editor's fields; then the footer buttons) and wrap from the last to the first without leaving the settings tab. The section list and every list, choice field, text field, checkbox, switch and button in every section and mode is a stop;
- a list, choice field, checkbox, switch or button that has focus SHALL show a visible focus indicator when focus came from the keyboard (a key press, Tab included, or a section change by key), and none after a pointer press until the next key press; a focused text field always shows it. When a list or an editor opens it takes focus on its first stop;
- a choice field (theme, remote kind, engine) behaves as a select does: enter, space, up or down on it opens its menu on the current option, and in the menu up and down move, enter picks, and escape closes it. Left and right do nothing on a choice field. Space toggles the focused checkbox or switch;
- enter does nothing on the section list (its section is already shown); it applies in the theme list, edits in the profile list, and saves in an editor from a text field or a checkbox; on a focused choice field it opens the menu instead;
- escape closes an open choice menu first; otherwise it cancels in a list and discards in an editor. Escape SHALL NOT close the settings tab.

Enter or space on a focused button SHALL activate that button alone: it SHALL NOT also run what enter does for the section (enter on a focused Cancel button cancels and does not save).

The editors' text fields SHALL be text inputs, as defined by the `text-input` capability, including input-method support. Every list entry, button and field SHALL also work with the mouse, and clicking a field SHALL focus it.

#### Scenario: Keyboard only
- **WHEN** the user opens settings, selects "Theme", presses down twice and then enter
- **THEN** the theme two places below the active one becomes the global theme

#### Scenario: Fix one digit of a color
- **WHEN** the background field holds `#1e1e2e`, and the user presses home, right twice, shift-right and types `f`
- **THEN** the field holds `#1f1e2e` and the window's terminals preview that background

#### Scenario: Tab moves focus
- **WHEN** the editor's name field has focus and the user presses tab
- **THEN** the foreground field has focus and shows the caret, and the name field shows none

#### Scenario: Up and down stay in a text field
- **WHEN** the editor's name field has focus and the user presses down
- **THEN** the name field still has focus

#### Scenario: Tab reaches the list
- **WHEN** the user goes to the Theme section by keyboard and presses end, then tab
- **THEN** the theme list had focus with its focus indicator and end selected the last theme, and tab moved focus to the first enabled footer button

#### Scenario: Tab reaches a select and shows focus
- **WHEN** the profile editor's name field has focus and the user presses tab
- **THEN** the Remote choice field has focus and shows its focus indicator

#### Scenario: Focus shows again after a pointer press
- **WHEN** the user pressed a control with the pointer, and then presses tab
- **THEN** the newly focused control shows its focus indicator

#### Scenario: Tab wraps inside the dialog
- **WHEN** the settings tab's last footer button has focus and the user presses tab
- **THEN** its first control, the section list, has focus, and the tab strip is not focused

#### Scenario: Close button in an editor
- **WHEN** the profile editor has an unsaved rename of `Shell` to `work`, and the user closes the settings tab
- **THEN** keyboard focus is on the tab that was active before settings opened, and the config file still names the profile `Shell`

#### Scenario: Close button in the delete question
- **WHEN** the settings tab asks whether to delete the custom theme `old` and the user closes the tab
- **THEN** `[themes.old]` is still in the config

#### Scenario: Focus returns to the tab
- **WHEN** the user opens settings from the second tab, then closes the settings tab
- **THEN** the second tab is active and has keyboard focus

#### Scenario: Enter on a focused button
- **WHEN** the theme editor has unsaved edits, the Discard button has focus, and the user presses enter
- **THEN** the editor discards its edits and nothing is written, and the settings tab does not also save

#### Scenario: Escape still steps back
- **WHEN** the theme editor is open and the user presses escape
- **THEN** the editor closes and the theme list is shown, and the settings tab stays open

#### Scenario: Escape in a list keeps the tab
- **WHEN** the profile list has focus and the user presses escape
- **THEN** the settings tab stays open and active

#### Scenario: Profile editing by keyboard
- **WHEN** the user selects "Profiles", moves to `Work`, presses enter, tabs to the theme field, presses enter to open its menu, then down and enter to pick the theme after the shown one, tabs to Save and presses enter
- **THEN** `Work`'s theme is saved as the theme after its previous one in the choice list, and the profile list is shown

#### Scenario: Choice menu by keyboard
- **WHEN** the profile editor's theme field has focus and the user presses down, down and enter
- **THEN** the first down opens the menu on the shown theme, the second moves to the theme after it, enter selects it, the menu is closed, and the editor is still open

#### Scenario: Left and right do nothing on a choice field
- **WHEN** a choice field has focus with its menu closed and the user presses left or right
- **THEN** the shown option is unchanged, no menu opens and nothing is written

#### Scenario: Escape closes the menu first
- **WHEN** a choice menu is open in the profile editor and the user presses escape
- **THEN** the menu closes, the editor stays open with its edits, and the field is unchanged

### Requirement: Applying fonts
Apply SHALL write the Fonts section's changed values to the config file, keeping its comments and everything else in it. The settings tab SHALL stay open on the Fonts section. A field left unchanged SHALL write nothing. When the config file can't be parsed, Apply SHALL write nothing and show the error.

#### Scenario: Choose a UI font
- **WHEN** the config has no `[ui_font]` and the user chooses UI font "Inter" and applies
- **THEN** the config gains `[ui_font]` with `family = ["Inter"]`, its comments are kept, and the chrome uses Inter

### Requirement: Applying clipboard settings
Apply SHALL write the Clipboard section's changed values to the config file, keeping its comments and everything else in it. The settings tab SHALL stay open, and the reload SHALL apply them to every open tab. A switch left unchanged SHALL write nothing. Cancel, escape, closing the settings tab, or leaving the section SHALL drop the changes.

#### Scenario: Turn on right-click paste
- **WHEN** the config has no `right_click`, and the user turns on "Right-click pastes" and applies
- **THEN** the config has `right_click = "paste"`, its comments are kept, the settings tab stays open, and a right-click in an open terminal tab with no text selected pastes

#### Scenario: Unchanged switch
- **WHEN** the user turns on "Copy on select" and applies, leaving "Right-click pastes" alone
- **THEN** the config gains `copy_on_select = true` and no `right_click` key

#### Scenario: Cancel drops the change
- **WHEN** the user turns on both switches and presses escape
- **THEN** the switches show the config's values, and the config file is unchanged

## ADDED Requirements

### Requirement: Closing the settings tab
Closing the settings tab (its `×` button, ctrl-shift-w or Close Tab while it is active, or a middle click on its face) SHALL end every preview, drop any editor's or form's unsaved changes, and write nothing. It SHALL then activate the tab that was active when settings opened, when that tab is still open, and otherwise the tab closing a tab activates. Nothing else SHALL close it: neither Apply, Save, escape, nor a click elsewhere.

#### Scenario: Close by shortcut
- **WHEN** the settings tab is active and the user presses ctrl-shift-w
- **THEN** the settings tab closes and nothing is written

#### Scenario: Save keeps the tab
- **WHEN** the user saves the profile editor
- **THEN** the profile list is shown and the settings tab is still open

### Requirement: Palettes over the settings tab
At most one palette SHALL be open at a time. A palette SHALL open over the settings tab as over any tab, and SHALL leave the settings tab's section, editor, edits and previews as they were. Window shortcuts SHALL act while the settings tab is active, as in any tab.

#### Scenario: Palette over the settings tab
- **WHEN** the settings tab is previewing a theme and the user presses ctrl-shift-p
- **THEN** the command palette opens, the preview stays, and closing the palette shows the settings tab as it was

#### Scenario: New tab from settings
- **WHEN** the settings tab is active and the user presses ctrl-shift-t
- **THEN** a tab with the default profile opens and is active, and the settings tab stays open

## REMOVED Requirements

### Requirement: One overlay at a time
**Reason**: Settings are a tab, not an overlay, so a palette no longer cancels them and window shortcuts no longer wait for them to close.
**Migration**: See "Palettes over the settings tab".
