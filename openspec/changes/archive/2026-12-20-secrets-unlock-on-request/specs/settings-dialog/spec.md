## MODIFIED Requirements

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

### Requirement: Secrets section with a store its provider locked
When the section finds the store locked although secrets were unlocked (the provider locked it itself), it SHALL show secrets as locked, disable Set, Replace and Delete, and offer Unlock. A Save or Delete that finds it so SHALL fail with "secrets are locked", keep its form or confirmation open, and show no prompt.

#### Scenario: Store locked by its provider
- **WHEN** the section listed the store, the provider has locked it since, and the user saves a new secret
- **THEN** no prompt appears, the form stays open saying secrets are locked, and the section offers Unlock
