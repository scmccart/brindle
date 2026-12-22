# Spec Delta

## MODIFIED Requirements

### Requirement: Dialog sections
The settings tab SHALL show a list of sections beside the selected section's content. The sections SHALL be "Profiles", "Remotes", "Secrets", "Theme", "Fonts", "Clipboard" and "Usage", in that order, and the settings tab SHALL open on "Profiles". The section SHALL NOT change while an editor has unsaved edits, by any key or a click (see "Section list keyboard" and "Leaving a section").

#### Scenario: Profiles section first
- **WHEN** the settings tab opens
- **THEN** the section list shows "Profiles", "Remotes", "Secrets", "Theme", "Fonts", "Clipboard" and "Usage", and "Profiles" is selected

#### Scenario: Theme section
- **WHEN** the settings tab opens and the user selects "Theme"
- **THEN** the theme list is shown with the active theme selected

#### Scenario: Editor holds the section
- **WHEN** the profile editor has unsaved edits and the user clicks "Theme", or moves focus to the "Theme" section's button and presses enter
- **THEN** the profile editor stays open with its edits

#### Scenario: Last section wraps
- **WHEN** "Usage" is shown, the section list is shown, the settings tab's last stop has focus, and the user presses tab
- **THEN** focus wraps to the first section's button, "Profiles", and "Usage" is still shown

#### Scenario: Keyboard-only section change
- **WHEN** the user opens the settings tab, moves focus with tab to the "Remotes" section's button, and presses enter
- **THEN** Remotes is shown, focus stays on the "Remotes" button with its focus indicator, and tab then moves focus to the "Secrets" button without showing it; tab from the "Usage" button moves to the sidebar trigger, and from it into the Remotes section's list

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

### Requirement: Keyboard and mouse use
The settings tab SHALL be fully operable from the keyboard:
- the theme list and the profile list are each a single Tab stop: while one has focus, up and down (also ctrl-p and ctrl-n) move its selection, home and end select its first and last entry, and enter does its list action. Up and down also open the menu of a focused choice field. They do nothing in an editor's text fields: tab moves between fields;
- alt-up and alt-down move the selected profile up or down in the profile list;
- tab and shift-tab move keyboard focus through the settings tab's controls (the section list's buttons while it is shown, then the sidebar trigger; then the section's list, or an editor's fields; then the footer buttons) and wrap from the last to the first without leaving the settings tab. Each section's button, the sidebar trigger, and every list, choice field, text field, checkbox, switch and button in every section and mode is a stop;
- a list, choice field, checkbox, switch or button that has focus SHALL show a visible focus indicator when focus came from the keyboard (a key press, Tab included, or a section change by key), and none after a pointer press until the next key press; a focused text field always shows it. When a list or an editor opens it takes focus on its first stop;
- a choice field (theme, remote kind, engine) behaves as a select does: enter, space, up or down on it opens its menu on the current option, and in the menu up and down move, enter picks, and escape closes it. Left and right do nothing on a choice field. Space toggles the focused checkbox or switch;
- enter or space on a section's button shows that section (nothing changes on the shown one's); enter applies in the theme list, edits in the profile list, and saves in an editor from a text field or a checkbox; on a focused choice field it opens the menu instead;
- escape closes an open choice menu first, then the section list's sheet in a narrow window; otherwise it cancels in a list and discards in an editor. Escape SHALL NOT close the settings tab.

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
- **WHEN** the user goes to the Theme section by keyboard and moves focus to the theme list, presses end, then tab
- **THEN** the theme list had focus with its focus indicator and end selected the last theme, and tab moved focus to the first enabled footer button

#### Scenario: Tab reaches a select and shows focus
- **WHEN** the profile editor's name field has focus and the user presses tab
- **THEN** the Remote choice field has focus and shows its focus indicator

#### Scenario: Focus shows again after a pointer press
- **WHEN** the user pressed a control with the pointer, and then presses tab
- **THEN** the newly focused control shows its focus indicator

#### Scenario: Tab wraps inside the dialog
- **WHEN** the section list is shown, the settings tab's last footer button has focus and the user presses tab
- **THEN** its first control, the "Profiles" section's button, has focus, and the tab strip is not focused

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

### Requirement: Section list keyboard
The section list SHALL be a sidebar menu whose sections' buttons are each a Tab stop of their own, in the list's order, the first stops of the settings tab's while the list is shown. Enter, space or a primary click on a section's button SHALL show that section, keyboard focus staying on the button; up, down, home and end SHALL do nothing there. ctrl-tab, ctrl-shift-tab, ctrl-pagedown and ctrl-pageup SHALL NOT change the section: as in any tab they switch the window's tabs, from every stop of the settings tab.

#### Scenario: Enter shows a section
- **WHEN** the "Usage" section's button has focus and the user presses enter
- **THEN** "Usage" is shown and focus stays on its button

#### Scenario: Arrows leave the section alone
- **WHEN** the "Profiles" section's button has focus and the user presses down, end or home
- **THEN** "Profiles" is still shown and its button still has focus

#### Scenario: End reaches Usage
- **WHEN** "Profiles" is shown, focus is on the "Clipboard" section's button, and the user presses tab, then enter
- **THEN** tab moved focus to the "Usage" section's button with its focus indicator, "Profiles" still shown, and enter showed "Usage" with focus staying on its button

#### Scenario: Tab keys switch tabs
- **WHEN** the settings tab is active between two terminal tabs with focus in its profile editor's name field, and the user presses ctrl-pagedown
- **THEN** the next tab is active, and switching back shows the profile editor as it was

## ADDED Requirements

### Requirement: Settings sidebar
The settings tab SHALL show its section list as a sidebar at the window's left, and the section's content beside it under a header holding the sidebar trigger and the section's name. The shown section's button SHALL be drawn active. The trigger, the sidebar's rail and the Toggle Sidebar command SHALL collapse the list out of sight and bring it back. The list SHALL be shown whenever a settings tab opens.

#### Scenario: Collapse and reopen
- **WHEN** the settings tab shows Fonts in a window 1200px wide and the user presses ctrl-shift-b, then ctrl-shift-b again
- **THEN** the section list was hidden and the Fonts content filled the tab, then the list is shown again with "Fonts" active

#### Scenario: Collapsed list is skipped by Tab
- **WHEN** the section list is collapsed and the settings tab's last footer button has focus, and the user presses tab
- **THEN** the sidebar trigger has focus

#### Scenario: Ctrl-b stays the terminal's
- **WHEN** a settings tab is open behind the active terminal tab and the user presses ctrl-b in the terminal
- **THEN** the terminal receives ctrl-b and the settings tab's section list is unchanged

#### Scenario: Header names the section
- **WHEN** the user shows the Clipboard section
- **THEN** the header beside the trigger reads `Clipboard`

#### Scenario: A new settings tab starts expanded
- **WHEN** the user collapses the section list, closes the settings tab and opens settings again
- **THEN** the section list is shown

### Requirement: Settings sidebar in a narrow window
In a window narrower than 768px, the settings tab SHALL hide its section list, and the sidebar trigger and the Toggle Sidebar command SHALL open it as a modal sheet from the left, which escape or a press outside it closes, giving focus back to what had it. Choosing a section in the sheet SHALL show the section and leave the sheet open.

#### Scenario: Choose a section in the sheet
- **WHEN** the window is 600px wide, the user presses the sidebar trigger, presses tab to the "Theme" button, enter, then escape
- **THEN** the sheet opened with the section list, Theme was shown behind it, escape closed the sheet, and focus is back on the trigger

### Requirement: Toggle Sidebar command
The "Toggle Sidebar" command, ctrl-shift-b by default and bindable as `toggle_sidebar`, SHALL toggle the active tab's sidebar wherever keyboard focus is in the window, a terminal or an agent zone included. The command palette SHALL list it only while the active tab has a sidebar; while none has, or while a dialog is open over the settings tab, the command SHALL do nothing. Its key SHALL still reach a focused terminal's program when the active tab has no sidebar, as any key Brindle doesn't act on does.

#### Scenario: Key in a terminal tab
- **WHEN** a terminal tab is active and the user presses ctrl-shift-b
- **THEN** no sidebar changes, and the program receives the key as it did before the command existed

#### Scenario: While a secret's form is open
- **WHEN** the settings tab shows the form for setting a secret and the user presses ctrl-shift-b
- **THEN** the section list is unchanged and focus stays in the form

#### Scenario: From the palette
- **WHEN** the settings tab is active and the user runs "Toggle Sidebar" from the command palette
- **THEN** the palette closes and the section list is collapsed

#### Scenario: Not listed without a sidebar
- **WHEN** a terminal tab is active and the user opens the command palette and types `sidebar`
- **THEN** "Toggle Sidebar" is not listed

#### Scenario: Rebound
- **WHEN** the config binds `ctrl-alt-s` to `toggle_sidebar` and the settings tab is active
- **THEN** ctrl-alt-s toggles the section list
