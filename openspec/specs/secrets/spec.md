# secrets Specification

## Purpose

Keep values that programs read from the environment, such as API keys and tokens, in the operating system's secret store instead of the config file or a user-level variable, and give them only to the programs whose profile, remote or global mappings name them.

## Requirements

### Requirement: Secrets are kept in the operating system's store
Brindle SHALL keep each secret's value in the operating system's secret store under the secret's name. On Linux the store SHALL be the freedesktop Secret Service, whichever provider owns it. On Windows each value SHALL be encrypted with a key that only a Windows Hello verification (PIN or biometric) yields, and the ciphertext kept in Credential Manager. No value SHALL be written to the config file, the state directory, a log or any other file.

#### Scenario: Set on Linux
- **WHEN** gnome-keyring runs on Linux and the user sets the secret `openai` to `sk-123`
- **THEN** the login collection holds an item for Brindle's secret `openai`, and no file Brindle writes contains `sk-123`

#### Scenario: Another Secret Service provider
- **WHEN** KeePassXC with Secret Service integration owns the Secret Service on Linux, and the user sets the secret `github`
- **THEN** the secret is stored in KeePassXC's database

#### Scenario: Set on Windows
- **WHEN** the user sets the secret `openai` on Windows
- **THEN** Windows Hello asks for the PIN or a biometric, and Credential Manager holds Brindle's entry for `openai`, whose stored bytes do not contain the value

### Requirement: Secret names
A secret's name SHALL be 1 to 64 characters, each an ASCII letter, digit, `.`, `_` or `-`. Names SHALL be compared exactly, case included. A name that breaks this rule SHALL be refused where it is given: in the config (a config error), in settings (the field marked invalid) or on the command line (a usage error).

#### Scenario: Invalid name refused
- **WHEN** the user runs `brindle secret set "my key"`
- **THEN** Brindle exits with status 2 and an error saying the name may only hold letters, digits, `.`, `_` and `-`, and nothing is stored

### Requirement: Values are never shown
Brindle SHALL offer no way to show a stored secret's value: not in settings, the command line, the command palette, a notification, a log, a debug dump or an error. Brindle SHALL show only a secret's name, and where it is mapped. Once a program has received a secret in its environment, what the program does with it is its own.

#### Scenario: Settings show names only
- **WHEN** the Secrets section lists the secret `openai`
- **THEN** its row shows `openai` and where it is mapped, and no control in the section shows its value

#### Scenario: Debug output
- **WHEN** a terminal starts with the secret `openai` mapped to `OPENAI_API_KEY`, and Brindle runs with `RUST_LOG=debug`
- **THEN** no log line contains the value, and any line naming the start's environment names `OPENAI_API_KEY` without its value

### Requirement: Secrets are resolved at each start
Each time Brindle starts a program, Brindle SHALL look up the secrets its mappings name and add them to the program's environment. This covers a terminal, an agent, a split, an agent started again and Continue conversation, local or remote, and the program that reads an Antigravity profile's limits. The program SHALL get the value stored at that moment. A program already running SHALL keep the environment it started with.

#### Scenario: Replaced secret applies to the next start
- **WHEN** a terminal runs with `OPENAI_API_KEY` from the secret `openai`, and the user replaces `openai`'s value and opens a new tab of the same profile
- **THEN** the new tab's `OPENAI_API_KEY` is the new value, and the first terminal's is unchanged

#### Scenario: Continue conversation looks up again
- **WHEN** an agent zone's agent has exited, the secret its profile maps has been replaced, and the user presses Continue conversation
- **THEN** the agent is started again with the replaced value

#### Scenario: Remote program
- **WHEN** a profile on the remote `a8` maps `OPENAI_API_KEY` to the secret `openai`, and the user opens a tab of it
- **THEN** the program on `a8` has `OPENAI_API_KEY` set to the value, and nothing on `a8` stores it

### Requirement: A variable without its secret is left out
A variable a mapping names whose secret Brindle can't give SHALL be left out of a local program's environment, rather than inherited from Brindle's own.

#### Scenario: Inherited value doesn't stand in
- **WHEN** Brindle's own environment has `OPENAI_API_KEY`, a profile maps it to a secret, secrets are locked after a dismissed prompt, and the user opens a local tab of the profile
- **THEN** the tab's program has no `OPENAI_API_KEY`

### Requirement: Limit reads never ask for an unlock
Reading an Antigravity profile's limits SHALL NOT ask for an unlock. While secrets are locked or unavailable, the limit reader SHALL start without them.

#### Scenario: Limit read while locked
- **WHEN** an Antigravity profile maps `GEMINI_API_KEY` to a secret, secrets are locked, and its zone comes into view, so Brindle reads its limits
- **THEN** no unlock prompt appears, and the limit reader starts without `GEMINI_API_KEY`

#### Scenario: Limit read while unlocked
- **WHEN** secrets are unlocked and Brindle reads an Antigravity profile's limits
- **THEN** the limit reader's environment holds the profile's mapped secrets

### Requirement: One lock for the whole instance
Brindle SHALL hold one lock state for its secrets: locked, unlocking, unlocked, or unavailable with its reason. An unlock SHALL last until Brindle exits or the workstation is locked, whichever is first. The lock SHALL be shared by every window of the instance.

#### Scenario: Two windows share one unlock
- **WHEN** the user unlocks secrets for a tab in one window, then opens a tab that maps a secret in another window of the same instance
- **THEN** the second tab starts without another prompt

### Requirement: The store is asked again after a workstation lock
After a workstation lock, the next start that needs a secret SHALL ask the store for an unlock again. On Windows that SHALL be a Windows Hello verification. On Linux the provider decides whether its unlock shows a prompt.

#### Scenario: Workstation lock ends an unlock on Windows
- **WHEN** secrets are unlocked on Windows, the user locks the workstation, signs back in, and opens a tab whose profile maps a secret
- **THEN** Windows Hello asks for the PIN or a biometric again before the tab's program starts

#### Scenario: Workstation lock on Linux with the collection still open
- **WHEN** secrets are unlocked on Linux with gnome-keyring, whose login collection stays open while the screen is locked, and the user locks the workstation, signs back in, and opens a tab whose profile maps a secret
- **THEN** Brindle asks the store for an unlock again, no prompt appears because the collection is open, and the tab starts with its secret

### Requirement: A store its provider locked is locked again
When a read finds the store locked although Brindle's lock is unlocked (the provider locked it itself), Brindle SHALL treat secrets as locked again. The starts that read it SHALL wait for one unlock, as any start does while locked.

#### Scenario: Provider locks the store itself
- **WHEN** secrets are unlocked, KeePassXC locks its database after a period of inactivity, and the user opens a tab whose profile maps a secret
- **THEN** one unlock prompt appears, the tab waits for it, and the tab starts with its secret once the prompt is passed

### Requirement: Starts wait for one unlock
A start that needs a secret while the store is locked SHALL wait. Brindle SHALL ask for an unlock once, however many starts wait. On Linux the request SHALL be the Secret Service's own unlock prompt, shown by its provider. On Windows it SHALL be a Windows Hello verification. While a start waits, its terminal or zone SHALL show one dim line saying it waits for secrets to unlock. Starts that need no secret SHALL NOT wait.

#### Scenario: Restore with a locked store
- **WHEN** Brindle restores a session of five tabs, three of whose profiles map secrets, while the store is locked
- **THEN** one unlock prompt appears, the two tabs without secrets start at once, and the other three each show that they wait for secrets until the unlock succeeds and they start

#### Scenario: Already unlocked by the provider
- **WHEN** the login collection was unlocked at sign-in on Linux, and the user opens a tab that maps a secret
- **THEN** the tab starts with the secret and no prompt appears

### Requirement: A failed unlock starts without secrets
When the unlock prompt is dismissed or fails, every waiting start SHALL go ahead without its secrets. Each such terminal or zone SHALL show one line naming the variables it started without and saying why. The window SHALL show one warning that secrets are locked, with an Unlock action. The store SHALL stay locked, so later starts that need a secret SHALL go ahead without them and say so, until an unlock succeeds.

#### Scenario: Dismissed prompt
- **WHEN** the user dismisses the unlock prompt while two tabs wait
- **THEN** both tabs' programs start, each terminal shows a line naming `OPENAI_API_KEY` as not set because secrets are locked, and the window shows one warning with an Unlock action

#### Scenario: Unlock afterwards
- **WHEN** secrets are locked after a dismissed prompt, and the user chooses the warning's Unlock action and passes the prompt
- **THEN** the warning goes away, the running programs keep their environment, and the next tab that maps a secret starts with it

### Requirement: No store
When no secret store can be reached, Brindle SHALL treat secrets as unavailable: no Secret Service provider runs on Linux and none can be started, or Windows reports no key credential support. Declining the Hello dialog SHALL be a dismissed unlock, not a missing store. Starts SHALL go ahead without their secrets, each terminal or zone saying so as for a failed unlock, and the window SHALL show one warning naming the reason. Brindle SHALL NOT keep values anywhere else.

#### Scenario: Dismissed Hello dialog
- **WHEN** Windows Hello is set up, and the user chooses another sign-in option in the Hello dialog an unlock shows
- **THEN** secrets are locked as after a dismissed prompt, and the window warning offers Unlock

#### Scenario: No provider on Linux
- **WHEN** no program owns the Secret Service on Linux, and the user opens a tab whose profile maps `GITHUB_TOKEN`
- **THEN** the tab's program starts without `GITHUB_TOKEN`, its terminal says the secret store isn't available, and the window warning names the missing Secret Service

#### Scenario: Windows Hello not set up
- **WHEN** the user has no Windows Hello PIN, and opens a tab whose profile maps a secret
- **THEN** the program starts without it, and the window warning says secrets need Windows Hello

### Requirement: A missing store is checked again
Checking whether the store is there SHALL show no prompt and create nothing in the store. A reason that can pass (no provider yet, Windows Hello not set up yet, a store failure) SHALL be checked again when next needed: by the next start that needs a secret, by the warning's Unlock action and the palette's Unlock Secrets, which are then offered, and when the Secrets section opens. Where the platform has no store Brindle uses, the warning SHALL offer no Unlock action.

#### Scenario: Provider started after Brindle
- **WHEN** Brindle started before KeePassXC, so secrets are unavailable, then KeePassXC starts and the user opens a tab whose profile maps a secret
- **THEN** Brindle finds the store, its unlock prompt appears, and the tab starts with its secret

#### Scenario: No prompt at launch
- **WHEN** Brindle starts, the Secret Service's provider has no default collection, and no start needs a secret
- **THEN** no prompt appears and no collection is created

### Requirement: A mapping to a missing secret
A mapping that names a secret that is not in the store SHALL leave its variable unset. The terminal or zone SHALL show a line naming the variable and the secret, and Brindle SHALL NOT show a window warning for it.

#### Scenario: Missing secret
- **WHEN** a profile maps `OPENAI_API_KEY` to `openai`, the store is unlocked and holds no `openai`, and the user opens a tab of it
- **THEN** the program starts without `OPENAI_API_KEY`, and its terminal shows a line saying `OPENAI_API_KEY` isn't set because the secret `openai` doesn't exist
