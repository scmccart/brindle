## ADDED Requirements

### Requirement: Unlock only when the user asks
Brindle SHALL show an unlock prompt only as the result of the user's own action in a focused Brindle window. The actions are:
- the window warning's Unlock;
- the command palette's Unlock Secrets;
- the Secrets section's Unlock;
- saving a secret in the Secrets section while the store holds no Brindle secret.

No start, restore, reconnect, timer, request from another process, or `brindle secret` command SHALL show one or start a Secret Service provider that isn't running.

#### Scenario: A provider the bus could start
- **WHEN** no program owns the Secret Service on Linux but the bus could start one (KWallet's `ksecretd`), the saved flag says a Brindle secret is held, and a session restore starts a tab that maps one
- **THEN** Brindle starts no provider and no prompt appears, the tab starts without its secret and says secrets are locked, and the window warning offers Unlock, which starts the provider

#### Scenario: Restore with nobody there
- **WHEN** Brindle restores a session at login while the store is locked, and three of its tabs' profiles map secrets
- **THEN** no prompt appears, every tab starts, the three each show a line naming their unset variables as locked, and the window shows one warning with Unlock

#### Scenario: Agent restart while the workstation is locked
- **WHEN** the workstation is locked and an agent zone whose profile maps a secret restarts its agent
- **THEN** no prompt appears, and the agent starts without the secret

### Requirement: Unlock is offered only with secrets set
Brindle SHALL check whether the store holds any Brindle secret without a prompt, and SHALL NOT search a locked Linux keyring. It SHALL use a listing where one can't prompt; else a saved flag, the outcome of the last listing of the open store (no names or values); else whether the config maps a secret. While none is held, or it isn't known, Brindle SHALL show no locked warning and offer no Unlock. Mappings to a missing secret SHALL report the secret as missing.

#### Scenario: No secrets set
- **WHEN** the store holds no Brindle secret, which a listing of it or the saved flag shows, the store is locked, and the user opens a tab whose profile maps `OPENAI_API_KEY` to `openai`
- **THEN** no prompt appears, no window warning appears, the palette doesn't offer Unlock Secrets, and the terminal says `OPENAI_API_KEY` isn't set because the secret `openai` doesn't exist

#### Scenario: Locked keyring never searched
- **WHEN** the Linux keyring is locked, its provider would answer a search with an unlock window, the saved flag says a Brindle secret is held, and a session restore starts a tab that maps one
- **THEN** Brindle reads the collection's locked state without searching it, no prompt appears, and the window warning offers Unlock

#### Scenario: No flag saved yet
- **WHEN** the Linux keyring is locked and no flag is saved
- **THEN** the window warning offers Unlock if the config maps a secret, and otherwise nothing offers Unlock

### Requirement: A workstation lock cancels a showing prompt
When the workstation locks while an unlock prompt shows, Brindle SHALL cancel the prompt, close its dialog where the platform allows, and treat the unlock as dismissed.

#### Scenario: Lock while Hello shows
- **WHEN** the user chooses Unlock on Windows, and the workstation locks before the Hello dialog is answered
- **THEN** Brindle cancels the verification, secrets stay locked with Unlock offered, and no dialog is left for when the user signs back in

## MODIFIED Requirements

### Requirement: The store is asked again after a workstation lock
A workstation lock SHALL end an unlock. Afterwards, starts SHALL read the store only if they can do so without a prompt. On Linux that means the provider's collection is open. On Windows Brindle holds no key after a lock, so secrets SHALL stay locked until the user chooses Unlock, which asks for a Windows Hello verification.

#### Scenario: Workstation lock ends an unlock on Windows
- **WHEN** secrets are unlocked on Windows, the user locks the workstation, signs back in, and opens a tab whose profile maps a secret
- **THEN** no prompt appears, the tab starts without the secret and says so, and the window warning offers Unlock, which asks Windows Hello for the PIN or a biometric

#### Scenario: Workstation lock on Linux with the collection still open
- **WHEN** secrets are unlocked on Linux with gnome-keyring, whose login collection stays open while the screen is locked, and the user locks the workstation, signs back in, and opens a tab whose profile maps a secret
- **THEN** Brindle finds the collection open without a prompt, and the tab starts with its secret

### Requirement: A store its provider locked is locked again
When a read finds the store locked although Brindle's lock is unlocked (the provider locked it itself), Brindle SHALL treat secrets as locked again. The start that read it SHALL go ahead without its secrets, and the window SHALL show the locked warning with Unlock. No prompt SHALL appear.

#### Scenario: Provider locks the store itself
- **WHEN** secrets are unlocked, KeePassXC locks its database after a period of inactivity, and the user opens a tab whose profile maps a secret
- **THEN** no prompt appears, the tab starts without its secret and says so, and the window warning offers Unlock

### Requirement: A failed unlock starts without secrets
A start that needs a secret while secrets are locked SHALL go ahead without them. That includes a start after an unlock the user dismissed or that failed. Each such terminal or zone SHALL show one line naming the variables it started without and saying why. While the store holds a Brindle secret, the window SHALL show one warning that secrets are locked, with an Unlock action. Starts that need no secret SHALL be unaffected.

#### Scenario: Dismissed prompt
- **WHEN** the user chooses Unlock, dismisses the prompt, and then opens two tabs whose profiles map `OPENAI_API_KEY`
- **THEN** both tabs' programs start, each terminal shows a line naming `OPENAI_API_KEY` as not set because secrets are locked, and the window shows one warning with an Unlock action

#### Scenario: Unlock afterwards
- **WHEN** secrets are locked after a dismissed prompt, and the user chooses the warning's Unlock action and passes the prompt
- **THEN** the warning goes away, the running programs keep their environment, and the next tab that maps a secret starts with it

### Requirement: No store
When no store can be reached (no Secret Service provider on Linux, no key credential support on Windows), secrets SHALL be unavailable. Declining the Hello dialog SHALL be a dismissed unlock, not a missing store. Starts SHALL go ahead without their secrets, each terminal or zone saying so, and the window SHALL show one warning naming the reason. Brindle SHALL NOT keep values anywhere else.

#### Scenario: Dismissed Hello dialog
- **WHEN** Windows Hello is set up, the user chooses Unlock, and the user picks another sign-in option in the Hello dialog
- **THEN** secrets are locked as after a dismissed prompt, and the window warning offers Unlock

#### Scenario: No provider on Linux
- **WHEN** no program owns the Secret Service on Linux and the bus can start none for it, and the user opens a tab whose profile maps `GITHUB_TOKEN`
- **THEN** the tab's program starts without `GITHUB_TOKEN`, its terminal says the secret store isn't available, and the window warning names the missing Secret Service

#### Scenario: Windows Hello not set up
- **WHEN** the user has no Windows Hello PIN, and opens a tab whose profile maps a secret
- **THEN** the program starts without it, and the window warning says secrets need Windows Hello

### Requirement: A missing store is checked again
Checking whether the store is there SHALL show no prompt and create nothing. A reason that can pass (no provider yet, Windows Hello not set up yet, a store failure) SHALL be checked again when next needed: at the next start that needs a secret, when the Secrets section opens, and from the warning's and the palette's Unlock, which then prompt only if the store is locked and holds a Brindle secret. Where the platform has no store, the warning SHALL offer no Unlock.

#### Scenario: Provider started after Brindle
- **WHEN** Brindle started before KeePassXC, so secrets are unavailable, then KeePassXC starts with its database locked, and the user opens a tab whose profile maps a secret
- **THEN** Brindle finds the store without a prompt, the tab starts without its secret, and the window warning offers Unlock

#### Scenario: No prompt at launch
- **WHEN** Brindle starts, the Secret Service's provider has no default collection, and no start needs a secret
- **THEN** no prompt appears and no collection is created

## REMOVED Requirements

### Requirement: Starts wait for one unlock
**Reason**: A start is not always the user's own action, and its prompt appeared with nobody present or with the workstation locked. Starts now read the store only without a prompt. The prompt comes only from an Unlock the user asks for ("Unlock only when the user asks").
**Migration**: None. A start that would have waited now starts without its secrets and says so. Choosing Unlock makes later starts get them.
