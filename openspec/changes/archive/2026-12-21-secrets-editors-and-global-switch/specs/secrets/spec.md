## ADDED Requirements

### Requirement: A start waits while secrets are locked
A start that needs a secret SHALL NOT start its program while secrets are locked or unlocking and a Brindle secret is known to be held (see "Unlock is offered only with secrets set"). This covers a terminal, an agent, a split, an agent started again and Continue conversation, local or remote. Its zone SHALL wait, and SHALL start once the store can give its secrets. Starts that need no secret SHALL be unaffected.

#### Scenario: Tab opened while locked
- **WHEN** secrets are locked, the store holds `openai`, and the user opens a tab whose profile maps `OPENAI_API_KEY` to `openai`
- **THEN** no program starts and no prompt appears, and the tab's zone shows the waiting overlay

#### Scenario: A start that needs no secret
- **WHEN** secrets are locked, the store holds `openai`, and the user opens a tab whose profile maps no secret, with no global secret set
- **THEN** its program starts at once

### Requirement: The waiting overlay
A waiting zone SHALL show an overlay in place of its program, naming the variables it waits for and why: secrets are locked, an unlock is in progress, or the store's unavailability reason. While locked it SHALL offer Unlock and nothing else; while unavailable for a reason that can pass it SHALL offer Check again; while an unlock is in progress it SHALL offer no action. The overlay SHALL show no value.

#### Scenario: Overlay while locked
- **WHEN** a zone waits for `OPENAI_API_KEY` from `openai` while secrets are locked
- **THEN** its overlay names `OPENAI_API_KEY`, says secrets are locked, and offers Unlock as its only action

#### Scenario: Overlay while the unlock prompt shows
- **WHEN** the user chooses Unlock in a waiting zone's overlay and the prompt shows
- **THEN** every waiting zone's overlay says it is waiting for the unlock and offers no action

### Requirement: One unlock starts every waiting zone
When an unlock succeeds, every waiting zone of the instance, in every window, SHALL start its program with the values stored at that moment, and its overlay SHALL go. A zone closed while it waited SHALL start nothing.

#### Scenario: Two windows waiting
- **WHEN** a zone waits in each of two windows, and the user chooses Unlock in one and passes the prompt
- **THEN** both zones' programs start with their secrets, and no second prompt appears

#### Scenario: Closed while waiting
- **WHEN** a zone waits, the user closes its tab, and then unlocks secrets
- **THEN** no program is started for the closed zone

### Requirement: A dismissed unlock keeps zones waiting
A dismissed or failed unlock SHALL leave secrets locked and every waiting zone waiting, its overlay offering Unlock again. No waiting zone SHALL start without its secrets.

#### Scenario: Dismissed prompt
- **WHEN** two zones wait, and the user chooses Unlock and dismisses the prompt
- **THEN** both zones still wait, no program has started, and each overlay offers Unlock

### Requirement: Global secrets under their own names
A secret the config lists as global SHALL go to every program Brindle starts, local or remote, as the variable of the same name, under the remote's and the profile's mappings and `env`. A global secret's name SHALL be a valid variable name: an ASCII letter or `_`, then letters, digits or `_`.

#### Scenario: Global secret
- **WHEN** `GITHUB_TOKEN` is a global secret, the store holds it, and the user opens any tab
- **THEN** the tab's program has `GITHUB_TOKEN` set to its value

#### Scenario: A global secret makes every start wait while locked
- **WHEN** `GITHUB_TOKEN` is a global secret, secrets are locked, and the user opens a tab of any profile
- **THEN** the tab's zone waits behind the overlay, naming `GITHUB_TOKEN`

## MODIFIED Requirements

### Requirement: Secrets are resolved at each start
Each time Brindle starts a program, Brindle SHALL look up the secrets its mappings and the global secrets name and add them to the program's environment. This covers a terminal, an agent, a split, an agent started again and Continue conversation, local or remote, and the program that reads an Antigravity profile's limits. The program SHALL get the value stored at that moment. A program already running SHALL keep the environment it started with.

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
- **WHEN** Brindle's own environment has `OPENAI_API_KEY`, a profile maps it to the secret `openai`, the store is unlocked and holds no `openai`, and the user opens a local tab of the profile
- **THEN** the tab's program has no `OPENAI_API_KEY`

### Requirement: Limit reads never ask for an unlock
Reading an Antigravity profile's limits SHALL NOT ask for an unlock. While secrets are locked, or unavailable for a reason that can pass, and the profile's start needs a secret, Brindle SHALL skip the read, and SHALL read again at the next time it would read once secrets are unlocked.

#### Scenario: Limit read while locked
- **WHEN** an Antigravity profile maps `GEMINI_API_KEY` to a secret, secrets are locked, and its zone comes into view, so Brindle would read its limits
- **THEN** no unlock prompt appears, and no limit reader starts

#### Scenario: Limit read while unlocked
- **WHEN** secrets are unlocked and Brindle reads an Antigravity profile's limits
- **THEN** the limit reader's environment holds the profile's mapped secrets

### Requirement: The store is asked again after a workstation lock
A workstation lock SHALL end an unlock. Afterwards, starts SHALL read the store only if they can do so without a prompt. On Linux that means the provider's collection is open. On Windows Brindle holds no key after a lock, so secrets SHALL stay locked until the user chooses Unlock, which asks for a Windows Hello verification.

#### Scenario: Workstation lock ends an unlock on Windows
- **WHEN** secrets are unlocked on Windows, the user locks the workstation, signs back in, and opens a tab whose profile maps a secret
- **THEN** no prompt appears, the tab's zone waits behind the overlay, and its Unlock asks Windows Hello for the PIN or a biometric

#### Scenario: Workstation lock on Linux with the collection still open
- **WHEN** secrets are unlocked on Linux with gnome-keyring, whose login collection stays open while the screen is locked, and the user locks the workstation, signs back in, and opens a tab whose profile maps a secret
- **THEN** Brindle finds the collection open without a prompt, and the tab starts with its secret

### Requirement: A store its provider locked is locked again
When a read finds the store locked although Brindle's lock is unlocked (the provider locked it itself), Brindle SHALL treat secrets as locked again. The start that read it SHALL wait behind the overlay, and the window SHALL show the locked warning with Unlock. No prompt SHALL appear.

#### Scenario: Provider locks the store itself
- **WHEN** secrets are unlocked, KeePassXC locks its database after a period of inactivity, and the user opens a tab whose profile maps a secret
- **THEN** no prompt appears, the tab's zone waits behind the overlay, and the window warning offers Unlock

### Requirement: No store
When no store can be reached (no Secret Service provider on Linux, no key credential support on Windows), secrets SHALL be unavailable. Declining the Hello dialog SHALL be a dismissed unlock, not a missing store. While the reason can pass and a Brindle secret is known to be held, starts that need a secret SHALL wait as while locked; otherwise they SHALL go ahead without their secrets, each terminal or zone saying so. The window SHALL show one warning naming the reason. Brindle SHALL NOT keep values anywhere else.

#### Scenario: Dismissed Hello dialog
- **WHEN** Windows Hello is set up, the user chooses Unlock, and the user picks another sign-in option in the Hello dialog
- **THEN** secrets are locked as after a dismissed prompt, and the window warning offers Unlock

#### Scenario: No provider on Linux
- **WHEN** no program owns the Secret Service on Linux and the bus can start none for it, the saved flag says a Brindle secret is held, and the user opens a tab whose profile maps `GITHUB_TOKEN`
- **THEN** the tab's zone waits, its overlay says the secret store isn't available and offers Check again, and the window warning names the missing Secret Service

#### Scenario: Windows Hello not set up
- **WHEN** the user has no Windows Hello PIN, no Brindle secret is known to be held, and the user opens a tab whose profile maps a secret
- **THEN** the program starts without it, its terminal says secrets need Windows Hello, and the window warning says so too

### Requirement: A missing store is checked again
Checking whether the store is there SHALL show no prompt and create nothing. A reason that can pass (no provider yet, Windows Hello not set up yet, a store failure) SHALL be checked again when next needed: at the next start that needs a secret, when the Secrets section opens, and from the warning's, the palette's and a waiting overlay's Unlock or Check again, which then prompt only if the store is locked and holds a Brindle secret. Where the platform has no store, nothing SHALL offer Unlock.

#### Scenario: Provider started after Brindle
- **WHEN** Brindle started before KeePassXC, so secrets are unavailable and a zone waits, then KeePassXC starts with its database locked, and the user chooses the overlay's Check again
- **THEN** Brindle finds the store without a prompt, the zone keeps waiting, and its overlay offers Unlock

#### Scenario: No prompt at launch
- **WHEN** Brindle starts, the Secret Service's provider has no default collection, and no start needs a secret
- **THEN** no prompt appears and no collection is created

### Requirement: Unlock only when the user asks
Brindle SHALL show an unlock prompt only as the result of the user's own action in a focused Brindle window. The actions are:
- the window warning's Unlock;
- a waiting zone overlay's Unlock;
- the command palette's Unlock Secrets;
- the Secrets section's Unlock;
- saving a secret in the Secrets section while the store holds no Brindle secret.

No start, restore, reconnect, timer, request from another process, or `brindle secret` command SHALL show one or start a Secret Service provider that isn't running.

#### Scenario: A provider the bus could start
- **WHEN** no program owns the Secret Service on Linux but the bus could start one (KWallet's `ksecretd`), the saved flag says a Brindle secret is held, and a session restore starts a tab that maps one
- **THEN** Brindle starts no provider and no prompt appears, the tab's zone waits behind the overlay, and its Unlock starts the provider

#### Scenario: Restore with nobody there
- **WHEN** Brindle restores a session at login while the store is locked, and three of its tabs' profiles map secrets
- **THEN** no prompt appears, the other tabs start, the three each wait behind an overlay naming their variables, and the window shows one warning with Unlock

#### Scenario: Agent restart while the workstation is locked
- **WHEN** the workstation is locked and an agent zone whose profile maps a secret restarts its agent
- **THEN** no prompt appears and the agent doesn't start, and the zone shows the waiting overlay

## REMOVED Requirements

### Requirement: A failed unlock starts without secrets
**Reason**: A start that needs a secret now waits while secrets are locked instead of going without (user feedback, 2026-12-21).
**Migration**: See "A start waits while secrets are locked", "The waiting overlay", "One unlock starts every waiting zone" and "A dismissed unlock keeps zones waiting".
