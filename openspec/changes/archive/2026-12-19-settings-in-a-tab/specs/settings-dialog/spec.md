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

### Requirement: Live theme preview
Selecting a theme in the list SHALL apply it at once to every tab in the window that follows the global theme, the settings tab among them. A tab follows the global theme when its profile sets no theme of its own. The preview SHALL also cover window chrome, the tab strip, and the settings tab's face. Tabs whose profile sets a theme SHALL keep it. The preview SHALL NOT change the config file or other windows, and a theme Apply wrote is no longer a preview.

#### Scenario: Preview while browsing
- **WHEN** the global theme is `brindle-dark` and the user moves the selection to `tokyo-night`
- **THEN** the terminals and tab strip redraw in `tokyo-night` immediately, and so does the settings tab's face

#### Scenario: Profile override untouched
- **WHEN** one tab's profile sets `theme = "gruvbox-dark"` and the user previews `tokyo-night`
- **THEN** that tab stays `gruvbox-dark` and the other tabs show `tokyo-night`

#### Scenario: Applied theme is not a preview
- **WHEN** the user applies `tokyo-night`, and the config's theme is later changed to `gruvbox-dark` while the settings tab is still open
- **THEN** the tabs that follow the global theme show `gruvbox-dark`

### Requirement: Font preview
While the Fonts section is shown, a valid change to any of its fields SHALL apply at once in the settings tab's window: a terminal font, size or line height change to every tab's terminals, which re-fit their grids to the new cell size, and a UI font change to the chrome, the settings tab included. A profile's own font size SHALL still win over Size on that profile's tabs. Cancel, closing the settings tab, or leaving the Fonts section without applying SHALL restore the fonts the config gives.

#### Scenario: Preview a terminal font
- **WHEN** the user chooses another Terminal font
- **THEN** every tab's terminal redraws in that family and its grid re-fits, before anything is written

#### Scenario: Cancel restores
- **WHEN** the user previews UI font "Inter" and size 18, then presses escape
- **THEN** the chrome and the terminals return to the config's fonts, nothing is written, and the settings tab stays open

#### Scenario: Closing the tab restores
- **WHEN** the user previews size 18 in the Fonts section and closes the settings tab
- **THEN** the terminals return to the config's size

### Requirement: Dialog sections
The settings tab SHALL show a list of sections beside the selected section's content. The sections SHALL be "Profiles", "Remotes", "Theme", "Fonts", "Clipboard" and "Usage", in that order, and the settings tab SHALL open on "Profiles". The section SHALL NOT change while an editor has unsaved edits, by any key or a click (see "Section list keyboard" and "Leaving a section").

#### Scenario: Profiles section first
- **WHEN** the settings tab opens
- **THEN** the section list shows "Profiles", "Remotes", "Theme", "Fonts", "Clipboard" and "Usage", and "Profiles" is selected

#### Scenario: Theme section
- **WHEN** the settings tab opens and the user selects "Theme"
- **THEN** the theme list is shown with the active theme selected

#### Scenario: Editor holds the section
- **WHEN** the profile editor has unsaved edits and the user clicks "Theme", or moves focus to the section list and presses down
- **THEN** the profile editor stays open with its edits

#### Scenario: Last section wraps
- **WHEN** the section list has focus on "Usage" and the user presses down
- **THEN** "Profiles" is shown

#### Scenario: Keyboard-only section change
- **WHEN** the user opens the settings tab, presses shift-tab, then down
- **THEN** focus is on the section list with its focus indicator, Remotes is shown, and tab then moves focus into the Remotes section's list

#### Scenario: Section shortcuts from anywhere
- **WHEN** a choice field, a list, a text field or a button in the settings tab has focus and the user presses ctrl-tab
- **THEN** the next tab of the window becomes active and the settings tab's section is unchanged

#### Scenario: Switch to Profiles
- **WHEN** the user previews `tokyo-night` in the theme list and then selects "Profiles"
- **THEN** the tabs show the active theme again and the profile list is shown

#### Scenario: Leave Fonts unapplied
- **WHEN** the user previews size 18 in the Fonts section and then selects "Theme"
- **THEN** the terminals return to the config's size and the theme list is shown

#### Scenario: Leave Clipboard unapplied
- **WHEN** the user turns on "Right-click pastes" in the Clipboard section and then selects "Profiles"
- **THEN** nothing is written, and the Clipboard section shows the config's values when it is selected again

### Requirement: Section list keyboard
The section list SHALL be a vertical tab list: a single Tab stop, the first of the settings tab's, where up and down select the previous and next section (wrapping), and home and end the first and last, each shown at once while focus stays on the list, the shown section showing a focus indicator while the list has keyboard focus. ctrl-tab, ctrl-shift-tab, ctrl-pagedown and ctrl-pageup SHALL NOT change the section: as in any tab they switch the window's tabs, from every stop of the settings tab.

#### Scenario: End reaches Usage
- **WHEN** the section list has focus on "Profiles" and the user presses end
- **THEN** "Usage" is shown and focus stays on the list

#### Scenario: Tab keys switch tabs
- **WHEN** the settings tab is active between two terminal tabs with focus in its profile editor's name field, and the user presses ctrl-pagedown
- **THEN** the next tab is active, and switching back shows the profile editor as it was

## ADDED Requirements

### Requirement: Closing the settings tab
Closing the settings tab (its `×`, ctrl-shift-w or Close Tab while active, or a middle click on its face) SHALL end every preview, drop unsaved changes, and write nothing. If it was the active tab, the tab that was active when settings opened SHALL then be active, if still open, else the one closing a tab activates. Closing it in the background SHALL leave the active tab alone. Nothing else SHALL close it: neither Apply, Save, escape, nor a click elsewhere.

#### Scenario: Close by shortcut
- **WHEN** the settings tab is active and the user presses ctrl-shift-w
- **THEN** the settings tab closes and nothing is written

#### Scenario: Close while another tab is active
- **WHEN** the settings tab is open behind a terminal tab and the user presses the settings tab's `×`
- **THEN** the settings tab closes and the terminal tab stays active

#### Scenario: Save keeps the tab
- **WHEN** the user saves the profile editor
- **THEN** the profile list is shown and the settings tab is still open

### Requirement: Palettes over the settings tab
At most one palette SHALL be open at a time. A palette SHALL open over the settings tab as over any tab, and SHALL leave the settings tab's section, editor, edits and previews as they were, with keyboard focus on the stop it had when the palette closes or the tab is shown again. Window shortcuts SHALL act while the settings tab is active, as in any tab.

#### Scenario: Palette over the settings tab
- **WHEN** the settings tab is previewing a theme and the user presses ctrl-shift-p
- **THEN** the command palette opens, the preview stays, and closing the palette shows the settings tab as it was

#### Scenario: Focus returns to its stop
- **WHEN** the profile editor's Theme field has focus, and the user opens the command palette and closes it, or switches to another tab and back
- **THEN** the Theme field has focus

#### Scenario: New tab from settings
- **WHEN** the settings tab is active and the user presses ctrl-shift-t
- **THEN** a tab with the default profile opens and is active, and the settings tab stays open

## REMOVED Requirements

### Requirement: One overlay at a time
**Reason**: Settings are a tab, not an overlay, so a palette no longer cancels them and window shortcuts no longer wait for them to close.
**Migration**: See "Palettes over the settings tab".
