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

## ADDED Requirements

### Requirement: Secrets section list
The Secrets section SHALL list every secret in the store by name, sorted, and every secret name the config maps that the store lacks, marked missing. Each row SHALL say where the name is mapped: global, each remote and each profile, with the variable. The section SHALL offer Set (a new secret), Replace and Delete for the selected row, and a "Global mappings" field. No control SHALL show a value.

#### Scenario: Listing
- **WHEN** the store holds `github` and `openai`, `[secrets]` maps `GITHUB_TOKEN` to `github`, and the profile `codex` maps `OPENAI_API_KEY` to `openai-2`
- **THEN** the list shows `github` (global `GITHUB_TOKEN`), `openai` (not mapped) and `openai-2` marked missing (`codex` `OPENAI_API_KEY`)

### Requirement: Setting a secret in settings
Set and Replace SHALL open a form with the secret's name (fixed for Replace) and a value field whose characters are masked. The value field SHALL have no control that unmasks it and SHALL refuse copying. Save SHALL store the value, unlocking the store first when it is locked, and close the form. Cancel or a failed unlock SHALL store nothing. A failed write SHALL keep the form open and show the reason.

#### Scenario: Set
- **WHEN** the user chooses Set, types `openai` as the name and `sk-123` as the value, and saves
- **THEN** the value field showed only mask characters, `openai` is listed, and the store holds `sk-123` for it

#### Scenario: Locked store
- **WHEN** secrets are locked, and the user saves a new value in the form
- **THEN** the unlock prompt appears, and the value is stored once it succeeds

#### Scenario: Copy refused
- **WHEN** the user selects the value field's text and presses ctrl-c
- **THEN** the clipboard is unchanged

### Requirement: Deleting a secret in settings
Delete SHALL ask for confirmation, naming every mapping of the secret, then remove it from the store. Its mappings SHALL stay in the config, and the row SHALL then show the name marked missing while any mapping remains.

#### Scenario: Delete a mapped secret
- **WHEN** the user deletes `github`, mapped as global `GITHUB_TOKEN`, and confirms
- **THEN** the store no longer holds `github`, and the list shows `github` marked missing (global `GITHUB_TOKEN`)

### Requirement: Secrets section without a store
While secrets are unavailable, the Secrets section SHALL show the reason and disable Set, Replace and Delete. It SHALL still show the config's mappings and allow editing them. Opening the section SHALL check again, without a prompt, whether the store is there, and while the reason can pass the section SHALL offer Unlock, which checks again. While secrets are locked, the section SHALL list the config's names, offer Unlock, and list the store's names once unlocked.

#### Scenario: No provider
- **WHEN** no Secret Service provider runs on Linux and the user opens the Secrets section
- **THEN** the section says the secret store isn't available and why, and Set, Replace and Delete are disabled

#### Scenario: Provider started since
- **WHEN** secrets were unavailable because no provider ran, KeePassXC has started since, and the user opens the Secrets section
- **THEN** the section shows secrets as locked with Unlock, and no prompt appears until the user chooses Unlock

### Requirement: Secrets section with a store its provider locked
When the section finds the store locked although secrets were unlocked (the provider locked it itself), it SHALL show secrets as locked and offer Unlock. A Save or Delete that finds it so SHALL ask for the unlock once and then complete.

#### Scenario: Store locked by its provider
- **WHEN** the section listed the store, the provider has locked it since, and the user saves a new secret
- **THEN** one unlock prompt appears, and once it is passed the secret is stored

### Requirement: Secret mappings in the editors
The profile editor and the remote editor SHALL each show a "Secrets" field beside the profile's "Environment" field, written `VAR=secret-name …` as "Environment" is written. The Secrets section's "Global mappings" field SHALL be written the same way. Invalid entries, and a variable also in the same scope's "Environment", SHALL be marked invalid and block saving. Saving SHALL write the scope's `secrets` table and keep the file's comments.

#### Scenario: Map a secret in a profile
- **WHEN** the user types `OPENAI_API_KEY=openai` in the profile editor's Secrets field for `codex` and saves
- **THEN** the config's `codex` profile has `secrets = { OPENAI_API_KEY = "openai" }`

#### Scenario: Clash with Environment
- **WHEN** the profile editor's Environment field holds `OPENAI_API_KEY=x` and its Secrets field `OPENAI_API_KEY=openai`
- **THEN** the Secrets field is marked invalid naming `OPENAI_API_KEY`, and Save is disabled
