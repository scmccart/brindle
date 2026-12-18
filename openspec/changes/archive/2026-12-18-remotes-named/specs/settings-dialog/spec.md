# Spec Delta

## MODIFIED Requirements

### Requirement: Dialog sections
The dialog SHALL show a list of sections beside the selected section's content. The sections SHALL be "Profiles", "Remotes", "Theme", "Fonts", "Clipboard" and "Usage", in that order, and the dialog SHALL open on "Profiles". The section SHALL NOT change while an editor has unsaved edits, by any key or a click (see "Section list keyboard" and "Leaving a section").

#### Scenario: Profiles section first
- **WHEN** the dialog opens
- **THEN** the section list shows "Profiles", "Remotes", "Theme", "Fonts", "Clipboard" and "Usage", and "Profiles" is selected

#### Scenario: Theme section
- **WHEN** the dialog opens and the user selects "Theme"
- **THEN** the theme list is shown with the active theme selected

#### Scenario: Editor holds the section
- **WHEN** the profile editor has unsaved edits and the user clicks "Theme", or moves focus to the section list and presses down
- **THEN** the profile editor stays open with its edits

#### Scenario: Last section wraps
- **WHEN** the section list has focus on "Usage" and the user presses down
- **THEN** "Profiles" is shown

#### Scenario: Keyboard-only section change
- **WHEN** the user opens the dialog, presses shift-tab, then down
- **THEN** focus is on the section list with its focus indicator, Remotes is shown, and tab then moves focus into the Remotes section's list

#### Scenario: Section shortcuts from anywhere
- **WHEN** a choice field, a list, a text field or a button in the dialog has focus and the user presses ctrl-tab
- **THEN** the next section is shown

#### Scenario: Switch to Profiles
- **WHEN** the user previews `tokyo-night` in the theme list and then selects "Profiles"
- **THEN** the tabs show the active theme again and the profile list is shown

#### Scenario: Leave Fonts unapplied
- **WHEN** the user previews size 18 in the Fonts section and then selects "Theme"
- **THEN** the terminals return to the config's size and the theme list is shown

#### Scenario: Leave Clipboard unapplied
- **WHEN** the user turns on "Right-click pastes" in the Clipboard section and then selects "Profiles"
- **THEN** nothing is written, and the Clipboard section shows the config's values when it is selected again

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

### Requirement: Agent profile fields
For an agent profile the editor SHALL also edit its starting options, whether its agent may run commands, and whether its zones share an agent process. Its remote's attachments directory SHALL be edited in the Remotes section, not here. Its command field SHALL say that an agent profile needs a command, where a terminal profile's says that blank means the user's shell. A terminal profile's editor SHALL show none of the agent's fields.

#### Scenario: Agent profile fields
- **WHEN** the user edits a local agent profile
- **THEN** the editor shows its name, remote, command, arguments, directory, environment, starting options, "Run commands", "Share agent process", theme, font size and default, and no Type field

#### Scenario: Terminal profile fields
- **WHEN** the user edits a terminal profile
- **THEN** the editor shows no starting options, no "Run commands" switch, no "Share agent process" switch and no Attachments field

#### Scenario: Sharing turned off
- **WHEN** the user turns "Share agent process" off for agent profile `Codex` and saves
- **THEN** the config file's `Codex` profile holds `share_process = false`, and turning it back on and saving removes the key

## ADDED Requirements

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
