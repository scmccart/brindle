# settings-dialog Specification

## Purpose
Let users change Brindle's settings from inside the app, see the effect live on their own terminals before committing, and save the result to the config file. The theme is the first setting covered, including creating and editing custom themes.

## Requirements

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

### Requirement: Theme list
The Theme section SHALL list every built-in theme followed by the user's custom themes, in a stable order. The active global theme SHALL be marked, and selected whenever the Theme section is shown. Each built-in theme SHALL be marked as built-in, with a lock icon whose tooltip says the theme is built in and New makes an editable copy, and each custom theme as custom. The custom themes SHALL be read from the config file even when another part of the file has an error. A custom theme that cannot be read SHALL be listed with its error and SHALL NOT be selectable. When the file can't be read, isn't valid TOML, or has a `themes` key that isn't a table, the section SHALL say so, naming the file and the cause, and list the custom themes of the config in effect.

#### Scenario: Custom theme listed
- **WHEN** the config defines `[themes.mine]` and `theme = "mine"`, and the user opens the dialog and selects "Theme"
- **THEN** "mine" is listed after the built-ins, marked custom and active, and is selected

#### Scenario: Built-in themes marked
- **WHEN** the user opens the dialog and selects "Theme"
- **THEN** `brindle-dark`, `brindle-light`, `tokyo-night`, `gruvbox-dark` and `solarized-dark` are each marked built-in with a lock icon, and no custom theme is

#### Scenario: Error elsewhere in the config
- **WHEN** the config has an unknown key `fontsize = 3` and defines `[themes.mine]`
- **THEN** "mine" is still listed in the dialog

#### Scenario: Themes of the wrong shape
- **WHEN** the config sets `themes = 3`, and the user opens the dialog and selects "Theme"
- **THEN** the section says `themes` in the config file is not a table, and lists the built-in themes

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

### Requirement: Creating a custom theme
"New" SHALL open the theme editor with a copy of the selected theme's colors and an unused name based on it. Built-in themes SHALL NOT be editable: while a built-in theme is selected, Edit SHALL be unavailable, and its key `e` SHALL open nothing and say that the theme is built in and that New makes an editable copy.

#### Scenario: Copy a built-in
- **WHEN** `tokyo-night` is selected and the user chooses New
- **THEN** the editor opens with `tokyo-night`'s colors and a name such as `tokyo-night-custom`

#### Scenario: Edit unavailable on a built-in
- **WHEN** `tokyo-night` is selected in the theme list
- **THEN** the Edit button is unavailable, and New and Apply are available

#### Scenario: Edit key on a built-in
- **WHEN** `tokyo-night` is selected and the user presses `e`
- **THEN** the list stays shown with `tokyo-night` selected, and the dialog says `tokyo-night` is built in and New makes an editable copy

#### Scenario: Edit a custom theme
- **WHEN** the custom theme `mine` is selected and the user presses `e`
- **THEN** the editor opens on `mine` under its own name

### Requirement: Theme editor colors
The editor SHALL show every theme color with a swatch and an editable hex field: foreground, background, cursor, cursor text, selection background, selection foreground, accent, the four search highlight colors (match background and foreground, focused match background and foreground), and the 16 ANSI colors labelled by name. Fields SHALL accept `#rrggbb` and `#rgb`. Each valid edit SHALL be previewed at once, as in the theme list. An invalid field SHALL be marked, SHALL keep the last valid color in the preview, and SHALL block saving.

#### Scenario: Edit previews immediately
- **WHEN** the user changes the background field to `#000000`
- **THEN** the swatch and the terminals behind the dialog turn black

#### Scenario: Invalid color
- **WHEN** the user types `#12345` in the cursor field
- **THEN** the field is marked invalid, the preview keeps the previous cursor color, and Save is unavailable

#### Scenario: Search colors listed
- **WHEN** the user opens the editor on `tokyo-night`
- **THEN** the search highlight fields are shown, pre-filled with the colors `tokyo-night` derives for them

### Requirement: Optional selection foreground
Selection foreground SHALL be clearable. A cleared selection foreground SHALL mean that selected cells keep their own colors. Cursor text, accent and the four search highlight colors SHALL always hold an explicit color, pre-filled with the effective color of the theme the editor was opened from.

#### Scenario: Clear selection foreground
- **WHEN** the user clears the selection foreground and saves
- **THEN** the saved theme has no `selection_foreground`, and selected text keeps its colors

#### Scenario: Search colors saved explicitly
- **WHEN** the user copies a built-in theme and saves it without touching the search fields
- **THEN** the saved theme has all four `search_*` keys, holding the colors the built-in theme derived

### Requirement: Theme names
A custom theme's name SHALL be non-empty after trimming, SHALL differ from every built-in theme name, and SHALL differ from every other custom theme's name. An invalid name SHALL be reported in the editor and SHALL block saving.

#### Scenario: Built-in name refused
- **WHEN** the user names a custom theme `tokyo-night`
- **THEN** the editor reports that the name belongs to a built-in theme and Save is unavailable

### Requirement: Saving a custom theme
Save in the editor SHALL write the theme to the config file as `[themes.<name>]`, with every color it holds written explicitly. The editor SHALL then return to the theme list with that theme selected and still previewed. Saving a theme SHALL NOT by itself change the global `theme`. Discard SHALL return to the list without writing, restoring the preview of the theme selected before editing.

#### Scenario: Save then apply
- **WHEN** the user creates `night-owl`, saves it, then presses enter in the list
- **THEN** the config contains `[themes.night-owl]` with all its colors and `theme = "night-owl"`

#### Scenario: Discard edits
- **WHEN** the user edits colors and chooses Discard
- **THEN** nothing is written, and the list shows and previews the previously selected theme

### Requirement: Renaming a custom theme
Changing a saved custom theme's name in the editor and saving SHALL rename its table in the config. The rename SHALL update the global `theme` and every profile `theme` that referred to the old name.

#### Scenario: Rename the active theme
- **WHEN** `theme = "mine"` and a profile sets `theme = "mine"`, and the user renames `mine` to `ours`
- **THEN** the config has `[themes.ours]`, `theme = "ours"` and the profile's `theme = "ours"`, and no `[themes.mine]`

### Requirement: Deleting a custom theme
Delete SHALL remove a custom theme's table from the config after the user confirms. Delete SHALL be refused, with the reason shown, while the global `theme` or any profile `theme` refers to the theme. Built-in themes SHALL NOT be deletable: while a built-in theme is selected, Delete SHALL be unavailable, and its keys SHALL ask nothing and say that the theme is built in.

#### Scenario: Delete an unused theme
- **WHEN** the user deletes the custom theme `old`, which nothing refers to, and confirms
- **THEN** `[themes.old]` is removed from the config and from the list

#### Scenario: Theme in use
- **WHEN** the user tries to delete the custom theme that is the global `theme`
- **THEN** the dialog says the theme is in use and nothing is removed

#### Scenario: Built-in theme
- **WHEN** `gruvbox-dark` is selected and the user presses `d`
- **THEN** no confirmation is asked, the Delete button is unavailable, and the dialog says `gruvbox-dark` is built in

### Requirement: Save failures are shown
When a save, rename or delete cannot be written, the settings tab SHALL keep the user's edits and preview, and show the reason. This includes a config file that is not valid TOML and a write error.

#### Scenario: Malformed config file
- **WHEN** the config file has a TOML syntax error and the user presses Apply
- **THEN** the settings tab shows that the config file must be fixed first, and the file is unchanged

### Requirement: Profile list
The Profiles section SHALL list every profile in config order, each with its ctrl-alt-N number (for the first nine), a short description of what it runs, and a marker on the default profile. When the config defines no profiles, the implicit "Shell" profile SHALL be listed. The profiles SHALL be read from the config file even when another part of the file has an error. A profile that cannot be read SHALL be listed with its error and SHALL NOT be editable. When the file can't be read, isn't valid TOML, or has a `profiles` key that isn't an array, the section SHALL be read-only and say so, naming what was being done, the file and the cause. A config file that doesn't exist SHALL read as an empty one.

#### Scenario: Profiles in order
- **WHEN** the config defines `Shell`, `tmux` and `Work`, with `default_profile = "work"`
- **THEN** the list shows `1 Shell`, `2 tmux` and `3 Work`, and `Work` is marked default

#### Scenario: Error elsewhere in the config
- **WHEN** the config has an unknown top-level key and defines a profile `Work`
- **THEN** `Work` is still listed and editable

#### Scenario: Unreadable config file
- **WHEN** the config file exists but can't be read, and the user selects "Profiles"
- **THEN** the section is read-only and says reading that file failed, with the path and the system's error

#### Scenario: No config file
- **WHEN** no config file exists and the user selects "Profiles"
- **THEN** the implicit "Shell" profile is listed and editable

### Requirement: Profile field validation
The editor SHALL mark invalid fields and SHALL block saving while any field is invalid:
- a name that is empty after trimming, or that matches another profile's name ignoring case;
- arguments that are not valid shell words, such as an unclosed quote;
- arguments from the file that can't be written as shell words, such as a word with a NUL character;
- an Environment or Secrets row that "Variable list validation" marks invalid;
- a font size that is not a number from 4 to 96.

#### Scenario: Duplicate name
- **WHEN** profiles `Shell` and `Work` exist and the user renames `Work` to `shell`
- **THEN** the name field is marked as already used, and Save is unavailable

#### Scenario: Unclosed quote
- **WHEN** the user types `-c "echo hi` as arguments
- **THEN** the arguments field is marked invalid and Save is unavailable

#### Scenario: Bad environment word
- **WHEN** the user adds an Environment row named `MY VAR`
- **THEN** that row is marked invalid because `MY VAR` isn't a variable name, and Save is unavailable

#### Scenario: Argument that can't be quoted
- **WHEN** a profile's `args` in the file holds a word with a NUL character, and the user edits that profile
- **THEN** the arguments field is marked invalid, saying the word can't be written as a shell word, and Save is unavailable

### Requirement: Profile preview
While the profile editor is open, a valid theme or font size SHALL apply at once to the open zones of the profile being edited, terminal and agent zones alike, in the dialog's window, and to no other zones. Choosing "follow global" SHALL show the global theme on those zones. Discard, cancel, or leaving the editor without saving SHALL restore those zones.

#### Scenario: Preview a profile theme
- **WHEN** two tabs use profile `Work`, one uses `Shell`, and the user sets `Work`'s theme to `tokyo-night` in the editor
- **THEN** both `Work` tabs show `tokyo-night` and the `Shell` tab is unchanged

#### Scenario: Discard restores
- **WHEN** the user previews font size 18 on `Work` and chooses Discard
- **THEN** the `Work` tabs return to their previous font size, and nothing is written

#### Scenario: Preview on an agent zone
- **WHEN** a tab holds an agent zone of the agent profile `Claude`, and the user sets `Claude`'s theme to `tokyo-night` in the editor
- **THEN** the agent zone shows `tokyo-night` before anything is written, and Discard puts its previous theme back

### Requirement: Saving a profile
Save in the profile editor SHALL write that profile's table in the config, keeping the file's comments and every other table, and return to the profile list with the profile selected. Blank fields SHALL be written as absent keys. Making a profile the default SHALL set `default_profile` to its name. When the config defined no profiles, saving SHALL write the implicit "Shell" profile as well, so it stays listed. The dialog SHALL stay open, and the config SHALL be reloaded at once.

#### Scenario: Save keeps comments
- **WHEN** the user changes `Shell`'s working directory to `~/src` and saves
- **THEN** the `Shell` table has `cwd = "~/src"`, and the comments around it are unchanged

#### Scenario: First profile edit on an empty config
- **WHEN** the config has no `[[profiles]]` and the user creates a profile `Work`
- **THEN** the config has a `Shell` profile followed by a `Work` profile

#### Scenario: Config changed underneath
- **WHEN** the profile being saved is no longer at its position with its name in the config file, because the file was edited since the dialog read it
- **THEN** nothing is written, and the dialog asks the user to reopen the section

### Requirement: Renaming a profile
Changing a profile's name and saving SHALL rename it in the config and SHALL update `default_profile` when it named the old name, ignoring case.

#### Scenario: Rename the default
- **WHEN** `default_profile = "work"` and the user renames `Work` to `Job`
- **THEN** the config has the profile `Job` and `default_profile = "Job"`

### Requirement: New and duplicate profiles
New SHALL open the editor for a terminal profile with default settings and an unused name, `Profile N`, whose Type field can make it an agent profile instead. Duplicate SHALL open the editor with a copy of the selected profile's settings and its type, named `<name> copy` (or `<name> copy N` when that is taken), and not marked default. The new profile SHALL be written after the last profile.

#### Scenario: Duplicate
- **WHEN** the user duplicates `Work`
- **THEN** the editor opens with `Work`'s settings, named `Work copy`

#### Scenario: Duplicate an agent profile
- **WHEN** the user duplicates the agent profile `Claude`, which sets `options = { mode = "plan" }` and `terminals = false`, and saves
- **THEN** the config has a second agent profile, `Claude copy`, with `Claude`'s command, arguments, `options = { mode = "plan" }` and `terminals = false`

### Requirement: Deleting a profile
Delete SHALL remove the selected profile from the config after the user confirms. Delete SHALL be refused, with the reason shown, for the only profile. When the deleted profile is the default, the confirmation SHALL say so, and deleting it SHALL remove `default_profile`. Open tabs of a deleted profile SHALL keep running unchanged.

#### Scenario: Delete the default
- **WHEN** `Work` is the default and the user deletes it and confirms
- **THEN** the `Work` table and `default_profile` are removed, and the first profile becomes the default

#### Scenario: Last profile
- **WHEN** only `Shell` is defined and the user tries to delete it
- **THEN** the dialog says the last profile can't be deleted and nothing is removed

### Requirement: Reordering profiles
alt-up and alt-down, and the move buttons, SHALL move the selected profile one place in the config and write the change at once, keeping each profile's comments with it. The list SHALL show the new ctrl-alt-N numbers.

#### Scenario: Move up
- **WHEN** the list is `Shell`, `tmux`, `Work` and the user selects `Work` and presses alt-up
- **THEN** the config order is `Shell`, `Work`, `tmux`, and ctrl-alt-2 opens `Work`

### Requirement: Remote target in the profile editor
The profile editor SHALL show a "Remote" choice of `none` and each remote defined under `[remotes]` by name, and no fields of a remote's own. A named remote SHALL show its target beneath the choice. Choosing `none` SHALL remove the profile's `remote` on save, and choosing a name SHALL write `remote = "<name>"`. A profile whose `remote` is an inline table SHALL open with no remote chosen and the choice marked with an error saying the inline table is no longer read and to define it under Remotes; Save SHALL be unavailable until a choice is made, and saving SHALL replace the table.

#### Scenario: Add an SSH target
- **WHEN** the config has `[remotes.A8]` with host `A8` and user `ubuntu`, and the user sets Remote to `A8` on profile `Work` and saves
- **THEN** the `Work` table has `remote = "A8"` and no other remote keys, and the editor showed `ssh:A8` beneath the choice

#### Scenario: Container target
- **WHEN** the config has `[remotes.box]` with engine `podman` and container `my-box`, and the user sets Remote to `box` and saves
- **THEN** the profile has `remote = "box"`, and the editor showed `container:my-box` beneath the choice

#### Scenario: Remove a target
- **WHEN** the user opens a remote profile, sets Remote to `none` and saves
- **THEN** the profile's table no longer has `remote`

#### Scenario: Existing target shown
- **WHEN** the user opens a profile with `remote = "A8"`, and `[remotes.A8]` has host `A8` and port `2222`
- **THEN** the editor shows Remote `A8` with its target beneath it, and no host or port field

#### Scenario: Connect at launch
- **WHEN** the user opens a profile with `remote = "A8"`, and `[remotes.A8]` has `connect_at_launch = true`
- **THEN** the profile editor shows no "Connect at launch" switch, and the remote editor of `A8` shows it on

#### Scenario: An inline table
- **WHEN** the user opens a profile whose config has `remote = { type = "ssh", host = "A8", port = 2222 }`
- **THEN** the editor shows no remote chosen, the choice says the inline table is no longer read and to define it under Remotes, and Save is unavailable

#### Scenario: An inline table replaced
- **WHEN** the config has `[remotes.A8]`, the user opens a profile with an inline remote table, sets Remote to `A8` and saves
- **THEN** the profile has `remote = "A8"` and no inline table

### Requirement: Remote target validation
In the remote editor, an `ssh` target SHALL need a non-blank host and a container target a non-blank container. A port SHALL be blank or a number from 1 to 65535. An invalid field SHALL be marked and SHALL block saving.

#### Scenario: Empty host
- **WHEN** the remote's type is `ssh` and the host is blank
- **THEN** the host field is marked invalid and Save is unavailable

#### Scenario: Bad port
- **WHEN** the user types `70000` as the port
- **THEN** the port field is marked invalid and Save is unavailable

### Requirement: Profile list shows the remote
The profile list SHALL show a remote profile's remote beside its name: the remote's name for a named remote, the name marked as not defined for a remote the config doesn't define, and an inline table marked as not read.

#### Scenario: Remote marked in the list
- **WHEN** profile `Work` sets `remote = "A8"`
- **THEN** its row shows `A8`

#### Scenario: Inline remote in the list
- **WHEN** profile `Work` has an inline remote table
- **THEN** its row shows `inline table (not read)`

#### Scenario: Undefined remote in the list
- **WHEN** profile `Lab` sets `remote = "lab"` and the config has no `[remotes.lab]`
- **THEN** its row shows `lab` marked not defined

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

### Requirement: Profile editor field list
The profile editor SHALL edit:
- name;
- command (blank means the user's shell for a terminal profile);
- arguments, as one line of shell words;
- working directory (blank means the default);
- environment, as a list of variable and value rows (see "Variable list editors");
- theme: "follow global", or any built-in or custom theme;
- font size (blank means the global size);
- whether the profile is the default.

Saving a profile SHALL NOT write `tmux`, `tmux_session` or `tmux_args`, and SHALL leave those keys out of the profile's table when the file still has them.

#### Scenario: Shell words
- **WHEN** the user enters `new-session -A -s "my work"` as arguments and saves
- **THEN** the saved `args` is `["new-session", "-A", "-s", "my work"]`

#### Scenario: Existing values shown as shell words
- **WHEN** a profile has `env = { PAGER = "less -R" }` and the user edits it
- **THEN** the Environment list has one row, `PAGER` with the value `less -R`

#### Scenario: Old tmux keys are dropped on save
- **WHEN** a profile table still has `tmux = "plain"` and the user edits and saves that profile
- **THEN** the saved table has no `tmux`, `tmux_session` or `tmux_args` key

### Requirement: Profile editor rows share one control height
The profile editor SHALL give every field row's control line at least the height of a text field, with its control centred in it, whatever the control: a text field, a choice, a switch or a checkbox. A validation error SHALL show beneath its row's control line at the message's natural height, wrapping when it is longer than the row is wide. No field's label SHALL wrap onto a second line.

#### Scenario: Switch row matches a text field row
- **WHEN** the user edits an ssh profile
- **THEN** the "Connect at launch" row is as tall as the "Host" row, and its switch is centred in that height

#### Scenario: A long error wraps
- **WHEN** a field shows a validation error longer than the row is wide
- **THEN** the message wraps onto further lines beneath the row, and the rows below it move down to make room

### Requirement: Fonts section
The Fonts section SHALL show four fields:
- **Terminal font**: "Default", then the installed families, monospace ones first;
- **Size**: a number from 4 to 96;
- **Line height**: a number from 0.8 to 3.0;
- **UI font**: "Default", then the installed families.

A family choice SHALL show the first installed family of the config's list for that font, or "Default" when none is installed. Values SHALL be read from the config file even when another part of it has an error.

#### Scenario: Current fonts shown
- **WHEN** the config has `font.family = ["Nonexistent", "Cascadia Mono"]`, `font.size = 13` and no `[ui_font]`, and the user opens the Fonts section
- **THEN** Terminal font shows "Cascadia Mono", Size shows 13, Line height shows the default 1.25, and UI font shows "Default"

### Requirement: Font field validation
A size or line height that is not a number in its range SHALL be marked invalid with the range, and Apply SHALL be disabled while any field is invalid.

#### Scenario: Size out of range
- **WHEN** the user types 200 into Size
- **THEN** Size is marked invalid with "4 to 96", and Apply is disabled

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

### Requirement: Applying fonts
Apply SHALL write the Fonts section's changed values to the config file, keeping its comments and everything else in it. The settings tab SHALL stay open on the Fonts section. A field left unchanged SHALL write nothing. When the config file can't be parsed, Apply SHALL write nothing and show the error.

#### Scenario: Choose a UI font
- **WHEN** the config has no `[ui_font]` and the user chooses UI font "Inter" and applies
- **THEN** the config gains `[ui_font]` with `family = ["Inter"]`, its comments are kept, and the chrome uses Inter

### Requirement: Family lists on apply
Applying a chosen family SHALL move it to the front of that font's `family` list (`[font]` for the terminal font, `[ui_font]` for the UI font), keeping the list's other entries after it as fallbacks. Applying "Default" SHALL remove that font's `family` key.

#### Scenario: Choose a listed fallback
- **WHEN** the config has `font.family = ["JetBrains Mono", "Cascadia Mono"]`, JetBrains Mono isn't installed, and the user chooses "Consolas" and applies
- **THEN** the config has `font.family = ["Consolas", "JetBrains Mono", "Cascadia Mono"]`

### Requirement: Clipboard section
The Clipboard section SHALL show two switches: "Copy on select" (`copy_on_select`) and "Right-click pastes" (on when `right_click` is `"paste"`). They SHALL show the config file's values even when another part of it has an error, and the config in effect's, read-only, when the file can't be parsed. Space SHALL toggle the focused switch, and enter SHALL apply, as Apply does.

#### Scenario: Current values shown
- **WHEN** the config has `copy_on_select = true` and no `right_click`, and the user opens the Clipboard section
- **THEN** "Copy on select" is on and "Right-click pastes" is off

#### Scenario: Unparseable config
- **WHEN** the config file has a TOML syntax error and the user opens the Clipboard section
- **THEN** the switches show the config in effect's values, the section says the file must be fixed first, and Apply is unavailable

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

### Requirement: Agent profiles in the profile list
The Profiles section SHALL list agent profiles in config order with the others, each row showing its agent description and marked as an agent. Edit, Duplicate, Delete and reordering SHALL work on an agent profile as on any profile, by their buttons, their keys and a double-click on its row, and it SHALL show the default marker when `default_profile` names it.

#### Scenario: Listed and marked
- **WHEN** the config defines `Shell` and an agent profile `Agent` running `agent-acp`
- **THEN** the list shows `2 Agent` with `agent · agent-acp`, marked as an agent, and Edit and Duplicate are available while it is selected

#### Scenario: Edit an agent profile
- **WHEN** the user selects `Agent` and presses enter
- **THEN** the profile editor opens on `Agent`, showing its command `agent-acp`

#### Scenario: Reordered intact
- **WHEN** the user selects `Agent` and presses alt-up
- **THEN** `Agent` is first in the config, and its table still has `type = "agent"`, its command, arguments and environment, and its comments

### Requirement: Agent profiles survive the dialog's writes
No write the settings dialog makes (saving another profile, renaming one, changing the default, reordering, deleting another profile, applying a theme, fonts or clipboard settings) SHALL change an agent profile's table, other than moving it whole. Saving the agent profile itself SHALL change only what the user changed in it.

#### Scenario: Saving another profile
- **WHEN** the config has an agent profile `Agent` and the user edits and saves `Shell`
- **THEN** the `Agent` table is unchanged, byte for byte

### Requirement: Agent profile fields
For an agent profile the editor SHALL also edit its starting options, whether its agent may run commands, whether its zones share an agent process, whether its agent gets Brindle's tools, and how its agent is paid for. A terminal profile's editor SHALL show none of the agent's fields.

#### Scenario: Agent profile fields
- **WHEN** the user edits a local agent profile
- **THEN** the editor shows its name, remote, command, arguments, directory, environment, starting options, "Run commands", "Share agent process", "Brindle tools", "Billing", theme, font size and default, and no Type field

#### Scenario: Terminal profile fields
- **WHEN** the user edits a terminal profile
- **THEN** the editor shows no starting options, no "Run commands" switch, no "Share agent process" switch, no "Brindle tools" switch, no "Billing" choice and no Attachments field

#### Scenario: Sharing turned off
- **WHEN** the user turns "Share agent process" off for agent profile `Codex` and saves
- **THEN** the config file's `Codex` profile holds `share_process = false`, and turning it back on and saving removes the key

### Requirement: What the editor says an edit reaches
For a terminal profile the editor SHALL say that command, arguments, directory and environment apply to new tabs only. For an agent profile it SHALL say that theme and font size show on the profile's zones now, that agents already running keep the rest while new zones and continued conversations take it, and that starting options apply to new conversations only.

#### Scenario: Agent profile note
- **WHEN** the user edits an agent profile
- **THEN** the note beside the editor's buttons says that running agents keep their settings, and that starting options apply to new conversations only

### Requirement: Agent profile validation
The editor SHALL mark these problems of an agent profile, each at its field and a starting option's at its row, and SHALL block saving while any is shown: a blank command; a starting option with a value and no key, or a key and no value; a key an earlier option of the profile already has; a key or value over 1 KiB, or holding a control character. These SHALL include every check the config makes on an agent profile when it loads, so a profile the editor saves loads.

#### Scenario: Agent profile without a command
- **WHEN** the user clears the command of the agent profile `Agent`
- **THEN** the command field is marked invalid, saying an agent profile needs a command, and Save is unavailable

#### Scenario: Repeated option key
- **WHEN** an agent profile's starting options have key `mode` with value `plan`, and the user adds another option with key `mode`
- **THEN** the second option's key is marked as already set, and Save is unavailable

#### Scenario: Option without a value
- **WHEN** the user adds a starting option with key `model` and leaves its value blank
- **THEN** that option's value is marked invalid and Save is unavailable

#### Scenario: Fixing a profile the config refused
- **WHEN** the config file has an agent profile `Agent` with no command, so Brindle runs on the default settings, and the user edits `Agent` in the dialog, types a command and saves
- **THEN** the config loads, and `Agent` is listed in the profile menu

### Requirement: The editor doesn't ask the agent
The editor SHALL NOT start, attach to or ask an agent: it SHALL NOT check whether the agent offers a starting option or value, nor whether the command can be found. A starting option the agent doesn't offer, and a command that can't start, SHALL be reported by the zone that runs the profile, as before.

#### Scenario: An option the agent doesn't offer
- **WHEN** the user saves the starting option `colour` `blue` on an agent profile whose agent offers no such option, and opens the profile
- **THEN** the save succeeds, and the new zone's conversation has a notice saying the agent doesn't offer `colour`

### Requirement: A profile save writes only what changed
Saving a profile SHALL write only what the user changed in the editor: a setting left as it was SHALL stay in the file as it is, its form and comments included. A changed environment or set of starting options SHALL be changed entry by entry, keeping the entries left as they were.

#### Scenario: Untouched settings stay as written
- **WHEN** an agent profile's starting options are written as a `[profiles.options]` table with a comment on its `mode` line, and the user changes only the profile's font size and saves
- **THEN** only the profile's `font_size` line differs in the file; the options table, its comment and the profile's other lines are as they were

#### Scenario: One option changed
- **WHEN** an agent profile has `options = { mode = "plan", model = "sonnet" }` and the user changes `model`'s value to `opus` and saves
- **THEN** the profile has `options = { mode = "plan", model = "opus" }`, with `mode` as it was

### Requirement: A profile save keeps the profile's type
A new agent profile SHALL be written with `type = "agent"`, and a new terminal profile with no `type`. When the table at the saved profile's place no longer has the type the editor opened it with, nothing SHALL be written, and the dialog SHALL ask the user to reopen the section, as for a profile that moved.

#### Scenario: Type changed underneath
- **WHEN** the user is editing the agent profile `Agent`, the config file is edited so that the profile at its place, still named `Agent`, sets no `type`, and the user saves
- **THEN** nothing is written, and the dialog asks the user to reopen the section

### Requirement: Profile type in the editor
The editor of a new profile, opened by New or Duplicate, SHALL show a "Type" choice field after the name, with the choices `terminal` and `agent`, which behaves as the editor's other choice fields do. Choosing a type SHALL show that type's fields and hide the other's. What the user typed into a hidden field SHALL be kept while the editor is open, and SHALL NOT be saved.

#### Scenario: Create an agent profile
- **WHEN** the user chooses New, sets Type to `agent`, the name to `Claude`, the command to `npx` and the arguments to `-y @agentclientprotocol/claude-agent-acp`, and saves
- **THEN** the config ends with a profile that has `name = "Claude"`, `type = "agent"`, `command = "npx"` and `args = ["-y", "@agentclientprotocol/claude-agent-acp"]`, and the profile menu lists `Claude` with `agent · npx`

#### Scenario: Hidden fields are not saved
- **WHEN** the user chooses New, sets Type to `agent`, adds the starting option `mode` `plan`, sets Type back to `terminal` and saves
- **THEN** the saved profile has no `type`, no `options` and no `terminals`

### Requirement: A saved profile's type is fixed
The editor of a saved profile SHALL NOT offer to change its type: it SHALL show no Type field, and its heading SHALL name an agent profile as one.

#### Scenario: Type is fixed once saved
- **WHEN** the user edits the saved agent profile `Claude`
- **THEN** the editor's heading reads `Edit agent "Claude"` and it has no Type field

### Requirement: Starting option rows
An agent profile's starting options SHALL be shown as rows, one per `options` entry in key order, each with a key field, a value field and a remove button, followed by an "Add option" button. "Add option" SHALL add an empty row and move keyboard focus to its key field; with 32 rows it SHALL be unavailable. Removing a row and saving SHALL remove its entry. A row whose key and value are both blank SHALL be left out of the save.

#### Scenario: Add a starting option
- **WHEN** the agent profile `Claude` has no `options`, and the user presses "Add option", types `mode` as the key and `plan` as the value, and saves
- **THEN** the `Claude` table has `options = { mode = "plan" }`

#### Scenario: Remove an option
- **WHEN** an agent profile has `options = { mode = "plan", model = "sonnet" }`, and the user removes the `mode` row and saves
- **THEN** the profile has `options = { model = "sonnet" }`

#### Scenario: At most 32 options
- **WHEN** an agent profile's editor shows 32 starting option rows
- **THEN** "Add option" is unavailable

### Requirement: Starting option values
A starting option's value of exactly `true` or `false` SHALL be saved as that boolean, and any other value as text; an option the user didn't change SHALL be saved as the file had it. The editor SHALL say how options are matched: a key is `mode`, `model`, `thought_level` or `model_config`, else an option's id or name; a value is a choice's value or name, or `true` or `false`; the model is set first.

#### Scenario: A flag
- **WHEN** the user adds a starting option with key `fast` and value `true` and saves
- **THEN** the profile's `options` has `fast = true`, a boolean

#### Scenario: Text kept as written
- **WHEN** an agent profile has `options = { fast = "true" }`, a string, and the user changes only its font size and saves
- **THEN** `fast` is still the string `"true"`

### Requirement: Run commands switch
An agent profile's editor SHALL show a "Run commands" switch, on when the profile's `terminals` is absent or `true`, with a note saying that the agent may then have commands run on its host as its user, outside any sandbox it applies itself. Turning it off and saving SHALL write `terminals = false`; turning it on and saving SHALL remove the key.

#### Scenario: Turn off commands
- **WHEN** the user turns off "Run commands" on the agent profile `Codex` and saves
- **THEN** the `Codex` table has `terminals = false`

#### Scenario: Turn commands back on
- **WHEN** an agent profile has `terminals = false`, and the user turns "Run commands" on and saves
- **THEN** the profile's table has no `terminals` key

### Requirement: Attachments directory of a remote agent profile
The remote editor SHALL show an "Attachments" field editing the remote's `attachments_dir`, blank meaning the remote user's cache directory. The profile editor SHALL NOT show it, for an agent or a terminal profile: a remote agent profile's attachments directory is edited in the Remotes section.

#### Scenario: Attachments on a remote
- **WHEN** the user edits remote `A8`, types `/data/brindle` as Attachments, and saves
- **THEN** `[remotes.A8]` has `attachments_dir = "/data/brindle"`

#### Scenario: Attachments on a remote agent
- **WHEN** the user edits the agent profile `Claude on A8`, which sets `remote = "A8"`
- **THEN** the editor shows no Attachments field

#### Scenario: Kept on a terminal profile
- **WHEN** `[remotes.A8]` sets `attachments_dir = "/data/brindle"`, and the user changes the font size of a terminal profile naming `A8` and saves
- **THEN** `[remotes.A8]` still has `attachments_dir = "/data/brindle"`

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

### Requirement: Leaving a section
Leaving the Theme section SHALL drop an unapplied theme preview and select the active theme again, leaving the Fonts section SHALL drop its unapplied changes and their preview, and leaving the Clipboard section SHALL drop its unapplied changes. Leaving the Usage section SHALL drop the answers it still waits for; it has nothing to apply.

#### Scenario: Leave Usage while a host answers
- **WHEN** the Usage section waits for a remote host's answer and the user selects "Profiles"
- **THEN** the profile list is shown, and the late answer changes nothing until "Usage" is selected again and asks anew

### Requirement: Usage section totals
The Usage section SHALL show, for a period chosen from "This month", "Last month", "7 days", "30 days", "90 days" and "All time" (7 days when first shown), each reachable host's usage ledger totals by agent profile, agent and model, and a sum of the hosts that gave them. A period of N days SHALL be the N UTC days ending today, and a month its UTC calendar month. The section SHALL ask again when shown and when the period changes, never blocking the dialog.

#### Scenario: Two hosts
- **WHEN** this machine's ledger holds 1000 output tokens for profile `Claude` and a connected SSH host's holds 500 for profile `Codex`, both today, and the user opens "Usage"
- **THEN** the section shows each host's row and a sum of 1500 output tokens

#### Scenario: A shorter period
- **WHEN** a host's ledger holds a turn from 20 days ago, and the user picks "7 days"
- **THEN** that turn is not in the totals, and picking "30 days" shows it

#### Scenario: Waiting for a host
- **WHEN** a host has not answered yet
- **THEN** the section shows it as loading and the other hosts' totals, and the user can still change section

#### Scenario: Last month
- **WHEN** today is 2026-12-18, a host's ledger holds a turn on 2026-11-30 and one on 2026-12-01, and the user picks "Last month"
- **THEN** the totals hold the turn of 2026-11-30 and not the other

#### Scenario: Last month on an older host
- **WHEN** the one host listed runs a terminal server that can't end a period on a given day, and the user picks "Last month"
- **THEN** the section says that host can't total a calendar month, shows none of its totals, and says the sum is of 0 of the 1 host listed

### Requirement: Usage section names the hosts it couldn't count
The section SHALL list each remote host the process has a connection to, and this machine. A host that is offline, refused the request or keeps no ledger SHALL be listed with why, and SHALL NOT count in the sum. The section SHALL NOT connect to a remote host to read its ledger.

#### Scenario: An offline host
- **WHEN** a remote host is offline
- **THEN** the section lists it as offline with its error, and the sum says it covers the other hosts

#### Scenario: An older server
- **WHEN** a host's server keeps no ledger
- **THEN** the section lists the host as keeping no usage ledger

### Requirement: Usage section keeps Brindle's count apart from the agents' figures
The section SHALL label its totals as Brindle's count of the conversations it started. It SHALL show each profile's last reported limits apart from them, as the agent reported them and with the time of the report in UTC (with its date when it isn't today's), and SHALL NOT reconcile the two: where an agent's own figure and Brindle's count differ, each is shown as it is.

#### Scenario: Limits as reported
- **WHEN** a Claude profile's last report put its five-hour window at 42%, reported today at 13:02 UTC
- **THEN** the section shows that window at 42% as reported at "13:02 UTC", apart from the totals

#### Scenario: A conversation's cost in its zone
- **WHEN** a Claude conversation was continued once, its current agent process reports 0.12 USD, and the ledger holds 0.42 USD for both processes
- **THEN** the zone and the section both show the ledger's 0.42 USD, and the dump keeps the agent process's own 0.12 USD

### Requirement: Usage section keeps a renamed profile's rows
Rows SHALL keep the profile name their conversations were started with. A row whose name is no current profile SHALL say so.

#### Scenario: A deleted profile
- **WHEN** the ledger holds rows for profile `Work` and no profile is named `Work`
- **THEN** the section shows those rows under `Work`, marked as no current profile

### Requirement: Remote list
The Remotes section SHALL list every remote under `[remotes]` in name order, each with its target (`ssh:<host>` or `container:<name>`) and how many profiles name it. The remotes SHALL be read from the config file even when another part of the file has an error. A remote that can't be read SHALL be listed with its error and SHALL NOT be editable.

#### Scenario: Remotes listed
- **WHEN** the config has `[remotes.A8]` (SSH host `A8`, named by two profiles) and `[remotes.box]` (container `devbox`, named by none)
- **THEN** the list shows `A8  ssh:A8  used by 2 profiles`, then `box  container:devbox`

#### Scenario: No remotes
- **WHEN** the config has no `[remotes]` and the user selects "Remotes"
- **THEN** the section says there are no remotes and offers New

### Requirement: Remote editor
New and edit SHALL open the remote editor with Name, Type (`ssh` or `container`), the type's fields (for `ssh` host, user, port, identity file and SSH arguments; for `container` engine, container and user), "Connect at launch" and Attachments. Fields of the other type SHALL be hidden.

#### Scenario: New SSH remote
- **WHEN** the user chooses New in the Remotes section, types name `lab`, host `A8` and user `ubuntu`, and saves
- **THEN** the config has `[remotes.lab]` with `type = "ssh"`, `host = "A8"` and `user = "ubuntu"` and no other keys, and the list shows `lab` selected

#### Scenario: Container remote
- **WHEN** the user sets Type to `container`, engine `podman` and container `my-box` and saves
- **THEN** the remote has `type = "container"`, `engine = "podman"` and `container = "my-box"`

#### Scenario: Connect at launch
- **WHEN** the user turns on "Connect at launch" for remote `lab` and saves
- **THEN** `[remotes.lab]` has `connect_at_launch = true`

### Requirement: Remote names
A remote's name SHALL be non-blank, SHALL use only letters, digits, `-`, `_` and `.`, and SHALL NOT be another remote's. An invalid name SHALL be marked and SHALL block saving.

#### Scenario: Taken name
- **WHEN** `[remotes.A8]` exists and the user names a new remote `A8`
- **THEN** the name field says the name is taken and Save is unavailable

#### Scenario: A space
- **WHEN** the user names a remote `my lab`
- **THEN** the name field is marked invalid and Save is unavailable

### Requirement: Renaming a remote
Saving a saved remote under a new name SHALL first warn that what is recorded under the old name won't carry over: its tabs and zones won't restore after a restart, and its recent directories and remembered agent options stay with the old name. Confirming SHALL rename the table, keeping its comments, and change every profile naming the old name, in one write; cancelling SHALL write nothing. Open tabs SHALL keep running.

#### Scenario: Rename a remote in use
- **WHEN** profiles `A8 shell` and `Claude on A8` set `remote = "A8"`, the user renames remote `A8` to `lab`, saves, and confirms the warning
- **THEN** the config has `[remotes.lab]` and no `[remotes.A8]`, both profiles have `remote = "lab"`, and their open tabs keep running

#### Scenario: The rename warning
- **WHEN** the user changes remote `A8`'s name to `lab` and saves
- **THEN** the editor warns that tabs on `A8` won't restore after a restart and that `A8`'s recent directories and remembered agent options won't carry over to `lab`, with Rename and Cancel, and the file is unchanged until Rename

#### Scenario: Rename cancelled
- **WHEN** the rename warning is shown and the user chooses Cancel
- **THEN** the file is unchanged and the editor still holds the name `lab`, unsaved

#### Scenario: Other edits don't warn
- **WHEN** the user changes remote `A8`'s host and saves, keeping its name
- **THEN** the remote is saved with no warning

### Requirement: Deleting a remote
Delete SHALL remove a remote's table from the config after the user confirms. Delete SHALL be refused, naming the profiles that name the remote, while any profile names it. Open tabs on the remote's host SHALL keep running.

#### Scenario: Delete an unused remote
- **WHEN** the user deletes remote `old`, which no profile names, and confirms
- **THEN** `[remotes.old]` is removed from the config and from the list

#### Scenario: Remote in use
- **WHEN** profiles `A8 shell` and `Claude on A8` name remote `A8` and the user tries to delete it
- **THEN** the dialog says `A8` is used by `A8 shell` and `Claude on A8`, and nothing is removed

### Requirement: A remote's default directory in the remote editor
The remote editor SHALL show a "Default directory" field editing the remote's `cwd`, blank meaning the home directory. A value that is neither absolute nor starts with `~` SHALL be marked and SHALL block saving. Saving SHALL write `cwd` only when the field isn't blank.

#### Scenario: Set
- **WHEN** the user edits remote `A8`, types `/srv/app` as Default directory, and saves
- **THEN** `[remotes.A8]` has `cwd = "/srv/app"`

#### Scenario: Blank
- **WHEN** the user clears the Default directory of remote `A8` and saves
- **THEN** `[remotes.A8]` has no `cwd`

#### Scenario: Relative
- **WHEN** the user types `src` as Default directory
- **THEN** the field is marked invalid, saying it must start with `/` or `~`, and Save is unavailable

### Requirement: Usage section shows every pool of an agent's quota
For a profile whose last reported limits are the agent's quota, the section SHALL show, apart from the totals, every pool and every window in it, each with its share used and reset, and a pool without windows with its state and description. A model's pool SHALL read its label, and extra usage its amount of its limit.

#### Scenario: Every pool
- **WHEN** a Claude profile's quota holds pool `plan` with `PT5H` at 10 and `P7D` at 3, pool `seven_day_fable` with `P7D` at 12, and pool `extra_usage` unavailable with no meters and description `Disabled by your organization`
- **THEN** the section shows, under that profile, `5h 10%`, `Week 3%` and `Fable weekly 12%`, each with its reset, and `Extra usage` as unavailable with `Disabled by your organization`

#### Scenario: Another model's pool
- **WHEN** a Claude profile's quota, reported while the conversation's model was `haiku`, holds pool `seven_day_fable` at `usedPercent` 2.7
- **THEN** the section shows `Fable weekly 2%` with its reset

#### Scenario: An exhausted pool without windows
- **WHEN** a Codex profile's quota holds pool `codex`'s `P30D` meter at 17 and pool `credits`, labelled `Credits`, with state `exhausted` and no meters
- **THEN** the section shows `30d 17%` and `Credits` as exhausted, and nothing reads `limit reached`

### Requirement: Usage section marks old limits
A profile's limits reported more than 6 hours before SHALL be marked as old beside their report's time. Newer ones SHALL NOT.

#### Scenario: An old report
- **WHEN** a profile's limits were reported yesterday at 08:00 UTC
- **THEN** the section shows them as reported at that date and time, marked as old

#### Scenario: A recent report
- **WHEN** a profile's limits were reported 10 minutes ago
- **THEN** they show no old mark

### Requirement: Usage section asks for fresh limits
When shown, the section SHALL ask each listed host that takes the request for fresh limits beside its totals, showing meanwhile the limits the totals' answer holds, and SHALL replace a host's limits with its answer. It SHALL NOT ask a host that doesn't take the request, and SHALL NOT start an agent to read its limits.

#### Scenario: A fresh read
- **WHEN** this machine runs a Codex agent process whose limits the ledger holds at 16%, its account is now at 17%, and the user opens "Usage"
- **THEN** the section shows 16% at first, then 17% with the new report's time

#### Scenario: An older host
- **WHEN** a connected host's server doesn't take the request
- **THEN** the section shows the limits in that host's totals' answer, and asks it nothing more

#### Scenario: Leaving before the answer
- **WHEN** the section waits for a host's fresh limits and the user selects "Profiles"
- **THEN** the late answer changes nothing until "Usage" is selected again and asks anew

### Requirement: Usage section reads Antigravity profiles' limits
The section's ask for fresh limits SHALL name each Antigravity agent profile that targets the host, whether or not a zone of it is open. A profile whose read failed SHALL show why and when, under its last reported limits or alone when it has none.

#### Scenario: No zone open
- **WHEN** the config has agent profile `Antigravity` with command `agy`, no zone of it is open, and the user opens "Usage"
- **THEN** the section shows that profile's groups and windows as `agy usage` read them on this machine

#### Scenario: A failed read
- **WHEN** the read of profile `Antigravity` failed with `retrieving quota summary: failed to retrieve user quota summary`
- **THEN** the section shows under that profile that its limits couldn't be read, with that reason and the time

### Requirement: Ask for directory in the profile editor
The profile editor SHALL show an "Ask for directory" choice of `default`, `always` and `never`, after the working directory, saying under it what `default` does for the profile's type. Saving SHALL write `ask_cwd = true` for `always`, `ask_cwd = false` for `never`, and no `ask_cwd` for `default`.

#### Scenario: Always
- **WHEN** the user sets Ask for directory to `always` on the terminal profile `Project` and saves
- **THEN** the `Project` table has `ask_cwd = true`

#### Scenario: Back to default
- **WHEN** a profile has `ask_cwd = false`, and the user sets Ask for directory to `default` and saves
- **THEN** the profile's table has no `ask_cwd`

#### Scenario: What default means
- **WHEN** the user edits an agent profile
- **THEN** the Ask for directory field says `default` asks when no working directory is set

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

### Requirement: Secrets section list
The Secrets section SHALL list every secret in the store by name, sorted, and every secret name the config maps or lists as global that the store lacks, marked missing. Each row SHALL say where the name is used: global, and each remote and each profile, with the variable. The section SHALL offer Set (a new secret), Replace and Delete for the selected row, and each row's Global switch. No control SHALL show a value.

#### Scenario: Listing
- **WHEN** the store holds `GITHUB_TOKEN` and `openai`, `global_secrets` lists `GITHUB_TOKEN`, and the profile `codex` maps `OPENAI_API_KEY` to `openai-2`
- **THEN** the list shows `GITHUB_TOKEN` (global), `openai` (not used) and `openai-2` marked missing (`codex` `OPENAI_API_KEY`)

### Requirement: Setting a secret in settings
Set and Replace SHALL open a form with the secret's name (fixed for Replace) and a masked value field that nothing unmasks and that refuses copying. Save SHALL store the value and close the form. While locked with a Brindle secret held, Set and Replace SHALL be disabled until the section's Unlock; while locked with none held, Save SHALL show the unlock prompt. Cancel or a failed unlock SHALL store nothing; a failed write SHALL keep the form open with the reason.

#### Scenario: Set
- **WHEN** the user chooses Set, types `openai` as the name and `sk-123` as the value, and saves
- **THEN** the value field showed only mask characters, `openai` is listed, and the store holds `sk-123` for it

#### Scenario: Locked store
- **WHEN** secrets are locked, the store holds `github`, and the user opens the Secrets section
- **THEN** Set, Replace and Delete are disabled, the section offers Unlock, and no prompt appears until the user chooses it

#### Scenario: First secret in a locked store
- **WHEN** the store is locked and holds no Brindle secret, and the user chooses Set, fills the form and saves
- **THEN** the unlock prompt appears, and the value is stored once it succeeds

#### Scenario: Copy refused
- **WHEN** the user selects the value field's text and presses ctrl-c
- **THEN** the clipboard is unchanged

### Requirement: Deleting a secret in settings
Delete SHALL ask for confirmation, naming every use of the secret, global included, then remove it from the store. Its mappings and its `global_secrets` entry SHALL stay in the config, and the row SHALL then show the name marked missing while any use remains.

#### Scenario: Delete a mapped secret
- **WHEN** the user deletes `GITHUB_TOKEN`, listed in `global_secrets`, and confirms
- **THEN** the store no longer holds `GITHUB_TOKEN`, and the list shows `GITHUB_TOKEN` marked missing (global)

### Requirement: Secrets section without a store
While secrets are unavailable, the Secrets section SHALL show the reason, disable Set, Replace and Delete, and still show and edit the config's mappings. Opening it SHALL check again, without a prompt, whether the store is there; while the reason can pass it SHALL offer Unlock, which checks again. While locked, it SHALL list the config's names, offer Unlock only when a Brindle secret is known to be held, and list the store's names once unlocked.

#### Scenario: No provider
- **WHEN** no Secret Service provider runs on Linux and the user opens the Secrets section
- **THEN** the section says the secret store isn't available and why, and Set, Replace and Delete are disabled

#### Scenario: Provider started since
- **WHEN** secrets were unavailable because no provider ran, KeePassXC has started since with a Brindle secret in its locked database, and the user opens the Secrets section
- **THEN** the section shows secrets as locked with Unlock, and no prompt appears until the user chooses Unlock

#### Scenario: Locked with nothing held
- **WHEN** the store is locked, no Brindle secret is known to be held and the config maps none, and the user opens the Secrets section
- **THEN** the section offers no Unlock, and no prompt appears

### Requirement: Secrets section with a store its provider locked
When the section finds the store locked although secrets were unlocked (the provider locked it itself), it SHALL show secrets as locked, disable Set, Replace and Delete, and offer Unlock. A Save or Delete that finds it so SHALL fail with "secrets are locked", keep its form or confirmation open, and show no prompt.

#### Scenario: Store locked by its provider
- **WHEN** the section listed the store, the provider has locked it since, and the user saves a new secret
- **THEN** no prompt appears, the form stays open saying secrets are locked, and the section offers Unlock

### Requirement: Secret mappings in the editors
The profile editor and the remote editor SHALL each show a "Secrets" list (see "Variable list editors"), beside the profile's "Environment" list. Saving SHALL write the scope's `secrets` table, leave it out when the list is empty, and keep the file's comments.

#### Scenario: Map a secret in a profile
- **WHEN** the user adds a Secrets row `OPENAI_API_KEY` with the secret `openai` in the profile editor for `codex` and saves
- **THEN** the config's `codex` profile has `secrets = { OPENAI_API_KEY = "openai" }`

#### Scenario: Map a secret in a remote
- **WHEN** the user adds a Secrets row `OPENAI_API_KEY` with the secret `openai-work` in the remote editor for `a8` and saves
- **THEN** `[remotes.a8]` has `secrets = { OPENAI_API_KEY = "openai-work" }`

#### Scenario: Clash with Environment
- **WHEN** the profile editor's Environment list has `OPENAI_API_KEY` and its Secrets list `OPENAI_API_KEY` mapped to `openai`
- **THEN** the Secrets row is marked invalid naming `OPENAI_API_KEY`, and Save is unavailable

### Requirement: Variable list editors
The profile editor's Environment and Secrets fields, and the remote editor's Secrets field, SHALL each be a list of rows. An Environment row SHALL hold a variable and a value; a Secrets row a variable and a secret chosen from the secrets the store holds (while the store can't be listed, the names the config already uses); no other name can be entered, and a row read from the file keeps its name. Each row SHALL have Remove, and the list SHALL have Add, which appends an empty row and focuses its variable. Rows SHALL open sorted by variable name, and a row added stays where it was added until the editor next opens.

#### Scenario: Add a variable
- **WHEN** the profile `Work` has no `env`, and the user chooses Add under Environment, types `PAGER` and `less -R`, and saves
- **THEN** the config's `Work` profile has `env = { PAGER = "less -R" }`

#### Scenario: Remove a mapping
- **WHEN** the profile `codex` maps `OPENAI_API_KEY` to `openai`, and the user chooses that row's Remove and saves
- **THEN** the config's `codex` profile has no `secrets` key

#### Scenario: Pick a secret
- **WHEN** the store holds `openai` and `github`, and the user adds a Secrets row and opens its secret field
- **THEN** the field offers `github` and `openai` to choose, and typing `other` offers no name to choose

#### Scenario: Rows open sorted
- **WHEN** the profile `Work` has `env = { PAGER = "less", EDITOR = "nvim" }` in that order, and the user edits `Work`
- **THEN** the Environment list shows `EDITOR` and then `PAGER`

#### Scenario: Missing secret read from the file
- **WHEN** the profile `codex` maps `OPENAI_API_KEY` to `openai-2`, which the store lacks, and the user edits `codex`
- **THEN** the row shows `openai-2`, and saving without changing it keeps the mapping

#### Scenario: Value with spaces and quotes
- **WHEN** the user adds an Environment row `GREETING` with the value `it's "here"` and saves
- **THEN** the saved `env` has `GREETING = "it's \"here\""`, with no shell quoting added

### Requirement: Variable list validation
Each row SHALL be checked alone, and an invalid row SHALL be marked with its reason and block saving: a variable that is empty or not a valid variable name; a variable another row of the same list has; for Secrets, a secret name that is empty or not a valid secret name, or a variable the same scope's Environment also has. A row with both fields empty SHALL be dropped on save.

#### Scenario: Duplicate variable
- **WHEN** the Environment list has two rows named `EDITOR`
- **THEN** the second row is marked as a duplicate of `EDITOR`, and Save is unavailable

#### Scenario: Empty row
- **WHEN** the user chooses Add under Environment, leaves the row empty, and saves
- **THEN** the save succeeds and writes no variable for it

### Requirement: Global switch per secret
Each row of the Secrets section SHALL have a "Global" switch, on while `global_secrets` lists the name. Turning it on or off SHALL write `global_secrets` at once and keep the file's comments. A row whose name isn't a valid variable name SHALL have its switch disabled, saying a global secret needs a variable name. A missing secret that `global_secrets` lists SHALL have its switch on, so it can be turned off.

#### Scenario: Make a secret global
- **WHEN** the store holds `GITHUB_TOKEN` and the user turns on its row's Global switch
- **THEN** the config has `global_secrets = ["GITHUB_TOKEN"]`, and the row says it is global

#### Scenario: Name that can't be global
- **WHEN** the store holds `openai-work`
- **THEN** its row's Global switch is disabled and says a global secret needs a variable name

### Requirement: Unlock in the locked alert
While the Secrets section shows secrets as locked and offers Unlock, the Unlock SHALL be the locked alert's action, and the section SHALL have no other Unlock button. While the store is unavailable for a reason that can pass, the unavailable alert's action SHALL be Check again.

#### Scenario: Locked alert
- **WHEN** secrets are locked, the store holds `github`, and the user opens the Secrets section
- **THEN** the "Secrets are locked" alert holds Unlock, and no other control in the section offers Unlock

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

### Requirement: Billing choice of an agent profile
An agent profile's editor SHALL show a "Billing" choice of "Automatic", "Subscription" and "API, billed per use", "Automatic" when `billing` is absent or `auto`, with a note that Automatic follows what the agent reports of its login. Choosing "Subscription" or "API, billed per use" and saving SHALL write `billing`; choosing "Automatic" and saving SHALL remove the key.

#### Scenario: Set to API
- **WHEN** the user chooses "API, billed per use" on the agent profile `Claude` and saves
- **THEN** the `Claude` table has `billing = "api"`

#### Scenario: Back to automatic
- **WHEN** an agent profile has `billing = "subscription"`, and the user chooses "Automatic" and saves
- **THEN** the profile's table has no `billing` key

### Requirement: Usage section keeps billed cost apart from subscription cost
The section SHALL show cost in separate columns, billed, a subscription's list price, and of unknown payment, never added together, in the rows and in the sum. It SHALL say that a subscription's cost is what the use would cost at list prices, and that billed cost is the agent's own estimate, the provider's invoice being the record. Under a host's rows it SHALL also say that a cost covers the whole turn, helper models included, on its main model's row.

#### Scenario: Both kinds
- **WHEN** a host's ledger holds 0.42 USD billed for profile `Claude API` and 1.10 USD of subscription cost for profile `Claude`
- **THEN** the section shows 0.42 USD in the billed column of `Claude API`'s row, 1.10 USD in the list price column of `Claude`'s row, and a sum of 0.42 USD billed and 1.10 USD list price, never 1.52 USD

### Requirement: Usage section lists the period's conversations
Below each host's totals the section SHALL list the host's conversations active in the period, newest first: title, profile, main model, last day, its tokens as one figure, and what it cost, each kind of cost apart as in the totals, at most 50 per host, then how many more there were. A conversation's figures SHALL be its whole totals, said as such. Its tokens SHALL be its input, output, cache reads and cache writes together, said as such, with thinking not added, since it is part of the output.

#### Scenario: A conversation's row
- **WHEN** this machine's ledger follows a conversation titled `Fix the parser` of profile `Claude`, last active today, with 0.42 USD billed, and the user opens "Usage" on "This month"
- **THEN** the conversations list shows `Fix the parser`, `Claude`, today's date and 0.42 USD in the billed column

#### Scenario: A conversation's tokens
- **WHEN** a conversation used 123456 input, 23456 output, 12345678 cache read, 2345678 cache write and 3456 thinking tokens
- **THEN** its row shows `14.8M` tokens

### Requirement: Usage section shows token counts short
The section SHALL show token counts short, as an agent zone's context usage does (`950`, `23.5k`, `123k`, `12.3M`, `1.3B`), and give assistive technology the whole count. It SHALL show costs, turns and requests in full.

#### Scenario: A large count
- **WHEN** a host's ledger holds 12345678 cache read tokens and 101.10 USD billed for profile `Claude`
- **THEN** the row shows `12.3M` and `$101.10`, and assistive technology reads the count as `12,345,678`

#### Scenario: Just under a million
- **WHEN** a row's input is 999950 tokens
- **THEN** it shows `1M`, never `1000k`

### Requirement: Usage section shows how each profile is paid for
Beside a profile's limits, or alone when it has none, the section SHALL show how its agent was last paid for: the plan's label as the agent last reported it (as `Claude Max` or `Anthropic API key`), or the profile's own `billing` when it sets one, and nothing when neither is known.

#### Scenario: Reported
- **WHEN** profile `Claude`'s agent last reported a subscription login labelled `Claude Max`
- **THEN** the section shows `Claude Max` beside that profile's limits

#### Scenario: Set by the profile
- **WHEN** profile `Copilot` sets `billing = "subscription"` and its agent reports no login
- **THEN** the section shows `Subscription (set in the profile)` for it

### Requirement: The Brindle tools switch
For an agent profile the editor SHALL show a "Brindle tools" switch, on unless the profile says otherwise, with a note that it lets the agent show files in the conversation.

#### Scenario: Turned off
- **WHEN** the user turns "Brindle tools" off for agent profile `Codex` and saves
- **THEN** the config file's `Codex` profile holds `brindle_tools = false`, and turning it back on and saving removes the key

### Requirement: An agent profile's command and attachments directory
An agent profile's command field SHALL say that an agent profile needs a command, where a terminal profile's says that blank means the user's shell. Its remote's attachments directory SHALL be edited in the Remotes section, not in the profile's editor.

#### Scenario: The command field
- **WHEN** the user edits an agent profile, then a terminal profile
- **THEN** the first's command field says that a command is needed, and the second's that blank means the user's shell
