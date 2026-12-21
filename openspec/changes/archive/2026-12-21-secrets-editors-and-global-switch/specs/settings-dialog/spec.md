## ADDED Requirements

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

## MODIFIED Requirements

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

### Requirement: Secrets section list
The Secrets section SHALL list every secret in the store by name, sorted, and every secret name the config maps or lists as global that the store lacks, marked missing. Each row SHALL say where the name is used: global, and each remote and each profile, with the variable. The section SHALL offer Set (a new secret), Replace and Delete for the selected row, and each row's Global switch. No control SHALL show a value.

#### Scenario: Listing
- **WHEN** the store holds `GITHUB_TOKEN` and `openai`, `global_secrets` lists `GITHUB_TOKEN`, and the profile `codex` maps `OPENAI_API_KEY` to `openai-2`
- **THEN** the list shows `GITHUB_TOKEN` (global), `openai` (not used) and `openai-2` marked missing (`codex` `OPENAI_API_KEY`)

### Requirement: Deleting a secret in settings
Delete SHALL ask for confirmation, naming every use of the secret, global included, then remove it from the store. Its mappings and its `global_secrets` entry SHALL stay in the config, and the row SHALL then show the name marked missing while any use remains.

#### Scenario: Delete a mapped secret
- **WHEN** the user deletes `GITHUB_TOKEN`, listed in `global_secrets`, and confirms
- **THEN** the store no longer holds `GITHUB_TOKEN`, and the list shows `GITHUB_TOKEN` marked missing (global)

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
