## MODIFIED Requirements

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

### Requirement: New and duplicate profiles
New SHALL open the editor for a terminal profile with default settings and an unused name, `Profile N`, whose Type field can make it an agent profile instead. Duplicate SHALL open the editor with a copy of the selected profile's settings and its type, named `<name> copy` (or `<name> copy N` when that is taken), and not marked default. The new profile SHALL be written after the last profile.

#### Scenario: Duplicate
- **WHEN** the user duplicates `Work`
- **THEN** the editor opens with `Work`'s settings, named `Work copy`

#### Scenario: Duplicate an agent profile
- **WHEN** the user duplicates the agent profile `Claude`, which sets `options = { mode = "plan" }` and `terminals = false`, and saves
- **THEN** the config has a second agent profile, `Claude copy`, with `Claude`'s command, arguments, `options = { mode = "plan" }` and `terminals = false`

### Requirement: Profile editor field list
The profile editor SHALL edit:
- name;
- command (blank means the user's shell for a terminal profile);
- arguments, as one line of shell words;
- working directory (blank means the default);
- environment, as one line of `KEY=value` shell words;
- theme: "follow global", or any built-in or custom theme;
- font size (blank means the global size);
- whether the profile is the default.

Saving a profile SHALL NOT write `tmux`, `tmux_session` or `tmux_args`, and SHALL leave those keys out of the profile's table when the file still has them.

#### Scenario: Shell words
- **WHEN** the user enters `new-session -A -s "my work"` as arguments and saves
- **THEN** the saved `args` is `["new-session", "-A", "-s", "my work"]`

#### Scenario: Existing values shown as shell words
- **WHEN** a profile has `env = { PAGER = "less -R" }` and the user edits it
- **THEN** the environment field reads `PAGER='less -R'`

#### Scenario: Old tmux keys are dropped on save
- **WHEN** a profile table still has `tmux = "plain"` and the user edits and saves that profile
- **THEN** the saved table has no `tmux`, `tmux_session` or `tmux_args` key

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

## ADDED Requirements

### Requirement: Agent profile fields
For an agent profile the editor SHALL also edit its starting options, whether its agent may run commands, and, on a remote target, the remote's attachments directory. Its command field SHALL say that an agent profile needs a command, where a terminal profile's says that blank means the user's shell. A terminal profile's editor SHALL show none of the agent's fields.

#### Scenario: Agent profile fields
- **WHEN** the user edits a local agent profile
- **THEN** the editor shows its name, remote, command, arguments, directory, environment, starting options, "Run commands", theme, font size and default, and no Type field

#### Scenario: Terminal profile fields
- **WHEN** the user edits a terminal profile
- **THEN** the editor shows no starting options, no "Run commands" switch and no Attachments field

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
On an `ssh` or `container` remote target, an agent profile's editor SHALL show an "Attachments" field editing the remote's `attachments_dir`, blank meaning the remote user's cache directory. A terminal profile's remote SHALL keep its `attachments_dir` through a save, without showing it.

#### Scenario: Attachments on a remote agent
- **WHEN** the user sets Remote to `ssh` with host `A8` on the agent profile `Claude on A8`, types `/data/brindle` as Attachments, and saves
- **THEN** the profile has `remote = { type = "ssh", host = "A8", attachments_dir = "/data/brindle" }`

#### Scenario: Kept on a terminal profile
- **WHEN** a terminal profile's remote sets `attachments_dir = "/data/brindle"`, and the user changes its host and saves
- **THEN** its remote still has `attachments_dir = "/data/brindle"`
