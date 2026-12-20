# Design

## Context

`env-secrets` built one lock per instance (`src/secrets/lock.rs`, pure) with the states Locked, `Unlocking { waiting }`, Refused, Unlocked, and Unavailable. A start that needs a secret sends `StartNeeds`. While locked, that event moves the lock to Unlocking, shows the prompt, and parks the start.

The limit reader already takes a quieter path, `start_secrets::ask_quietly`. It reads the store if it can do so without a prompt, and otherwise goes ahead without the secrets. This change makes the quiet path the only path a start has. The only remaining source of a prompt is the user asking for one.

The CLI (`src/secrets/cli.rs`) acts on the store directly in its own process, and calls `unlock` when the store is locked.

## Goals / Non-Goals

**Goals:**
- No unlock prompt without a user action in a focused Brindle window.
- No unlock prompt while the store holds no Brindle secret, apart from saving the first one.
- No prompt survives a workstation lock.
- The CLI never prompts.

**Non-Goals:**
- Changing where values live, or how they are encrypted.
- Changing the Linux provider's own behaviour. gnome-keyring can still prompt on its own for other programs.
- Detecting presence through idle time or the camera.

## Decisions

### 1. Starts read without a prompt, or go without (pure model)

`LockEvent::StartNeeds` and the `Unlocking { waiting }` list go away. A start asks the store for its values through a no-prompt read, `Effect::ReadQuietly`:
- **Windows:** the in-memory key when Brindle holds it. Otherwise the read reports Locked without calling Hello.
- **Linux:** `Collection::is_locked` first. Only an open collection is read, and Brindle never calls `unlock()` or reads a locked item from a start.

A locked result starts the program without its secrets, and shows the existing "not set because secrets are locked" line. When the store holds a Brindle secret, the lock moves to Locked and the window warning appears. There is no per-start wait state, which removes `Unlocking.waiting` and the "waits for secrets to unlock" line (types R1).

Why not keep the wait and only hold the prompt back? A start parked on a prompt that never comes is a hang. Starting without the secrets, with Unlock on offer, is the failure path `env-secrets` already has (railway R6).

### 2. A prompt needs an asked unlock (pure model)

`LockEvent::UnlockAsked` stays the only event whose effect is `Effect::Prompt`. These send it:
- the window warning's Unlock;
- the palette's Unlock Secrets;
- the Secrets section's Unlock;
- Save of the first secret in an empty store.

Each comes from a key or pointer action dispatched in a focused window. Nothing on a timer, a restore, a reconnect, or the instance pipe sends it. The model has no other route to `Prompt`, and its unit tests pin that: no event sequence without `UnlockAsked` yields `Prompt`.

The model also enforces both halves of the rule rather than leaving them to the views (review S3). Whether the store holds a Brindle secret is a closed `Held::{Unknown, Empty, Secrets}`, and "not checked yet" is never read as "holds none" (types R1). The warning's, the palette's and the section's Unlock send `UnlockAsked`, which prompts only from `Locked { Secrets }`. The first secret's Save sends `FirstSecretAsked`, which prompts only from `Locked { Empty }`. From `Unknown`, either ask runs a check first: Unlock then waits to be offered, and the Save waits in `CheckingFirst`, whose check prompts only when it finds the store holding none. A no-store answer while a prompt shows cancels the prompt (review S2).

### 3. "The store holds a Brindle secret" without a prompt (seam)

Each platform's `OsStore::list` answers without a prompt (ports R4, R8), and `Store::look` reads it:
- **Linux:** the default collection's `Locked` property first, which never prompts. Only an open collection is searched (its own `SearchItems` on the application attribute); a locked one answers `StoreError::Locked` and is never searched (review S5). No default collection holds none, and nothing is searched.
- **Windows:** `CredEnumerateW` with filter `brindle-secret:*`, locked or not. Credential Manager needs no Hello and never prompts.
- **Other platforms:** no store.

**The saved flag (review S5).** KeePassXC's "unlock before search" option turns a `SearchItems` on a locked database into its unlock window, which would then appear at a restore, from the limit-read timer, or from `brindle secret list`, with nobody there. So a locked keyring is never searched, and Brindle keeps a flag instead: one bool, the outcome of the last listing of an open store, with no name and no value. It lives in the state directory beside the session file (`secrets-held`; the stand-in's is `secrets-held.stand-in`), written through the state files' private, atomic writer that main hands in (`store/held_flag.rs`), off the UI thread. `Store` updates it, on every platform, after each listing that names the store's secrets, each Set, and each Delete (which lists again).

What a look saw is `Seen::{Listed { holds_secrets }, Locked { flag }}`, and the pure `lock::held_of(seen, config_maps)` decides: a listing says; else the flag; else, when the config maps any secret, one counts as held (for a start, its own mapping); else `Held::Unknown`. The lock model gets `HoldsSecrets(Held)` and keeps it (types R1). `WindowWarning` and the palette's offer read it: with none, or not known, the warning is not shown and Unlock is not offered. A check that can't tell keeps what was known. From `CheckingFirst`, a check that can't tell prompts, as one finding none does: the first secret's Save is the person's own action, and the only way such a store gets its first secret. The check runs when the lock is first needed, when the Secrets section opens, and after each Set and Delete.

**A provider the bus could start.** A call to `org.freedesktop.secrets` while nobody owns the name has the bus start the provider it can activate, such as KWallet's `ksecretd`, which may open its wallet with a prompt of its own, with nobody there. So on Linux every call but the unlock first asks the bus for the name's owner (`GetNameOwner`, which starts nothing), and with none it calls nothing: the store reads as locked and not listed, so the saved flag speaks for it as for a locked keyring, and each later call asks again, so a provider started since (by the person, or another program) is found without Brindle starting it. The writes' raw calls go to the owner's unique name, which the bus never activates. Only the unlock, the person's Unlock or the first secret's Save, starts the provider (`StartServiceByName`); the CLI never calls it. A NO_AUTO_START flag would do the same per message, but `oo7`'s proxies send to the well-known name with no way to set it. Why locked rather than a new `Unavailable` reason: the Unlock must still be able to start the provider, and whether to offer it is the flag's question, which `Seen::Locked` already asks; an unavailable store would warn even while the flag says none is held. The seam alone changes (`store/linux.rs`).

The section shows a locked store it may not list as `StoreView::Unlisted(held)`: the config's names alone, with Set, Replace and Delete behind Unlock while a secret is held.

### 4. A workstation lock cancels a showing prompt (seam)

`WorkstationLocked` already forgets the key. While a prompt shows, it now also cancels it:
- **Windows:** `IAsyncOperation::Cancel` on the `RequestSignAsync` or `RequestCreateAsync` operation.
- **Linux:** `org.freedesktop.Secret.Prompt.Dismiss` on the prompt object, where oo7 exposes it. Otherwise Brindle drops the result when it comes, and the outcome counts as dismissed.

The prompt task is held as an abortable handle in `Secrets`, and the outcome is `UnlockFailed(Dismissed)`. A task verifies, on each platform, that cancelling closes the dialog. Where the platform can't close it, the manual check records that, and the result is still discarded.

A lock can race an unlock whose prompt was just passed (review B1). So the entity fires the cancel before it spawns `forget`, and the unlock checks the cancel before each prompting call (on Windows, before `RequestCreateAsync`, before `RequestSignAsync`, and so between them). What the unlock gained is kept in a pure `KeySlot` with a generation that each `forget` bumps under the slot's mutex. The unlock takes the generation when it begins, and keeps its key only if no forget came since and its cancel hasn't fired. So no key outlives the lock, whichever runs first.

### 5. The Secrets section stops unlocking on write (shell)

While locked, Set, Replace, and Delete are disabled, and the section shows Unlock. Save of a first secret into an empty store is the one write that prompts. It is the user's own action in the window, and the store can't be opened for it any other way. A write that finds the store locked by its provider fails with "secrets are locked" and keeps the form open. It no longer asks again.

### 6. The CLI never prompts; set and rm hand off to an unlocked instance

`brindle secret list` lists names with the no-prompt listing in decision 3. Where that answers locked (a locked Linux keyring, review S5), it hands `SecretRequest`'s sibling `SecretAsk::List` to the running instance (op `list` on the same line), which lists its store only while its secrets are unlocked and answers `names: A B …`; otherwise it exits 1 with "secrets are locked; unlock them in Brindle". On Windows it stays direct.

`set` and `rm` first try the store without a prompt:
- **Linux:** an open collection. Its `CreateItem` and `Item.Delete` are called over raw zbus, not through `oo7`, which follows a prompt the provider answers with (review S4: the provider may lock the collection between the check and the call, or ask to confirm a deletion). Such a prompt is dismissed unshown, and the write answers locked. The value goes in Brindle's own encrypted session, through `oo7`'s `unstable` D-Bus types. No default collection counts as locked, never as open (review S6).
- **Windows:** never, since a new process has no key.

If that can't be done, they send the running instance a new request over the existing single-instance pipe: `Forward::Secret(SecretRequest::{Set { name, value }, Remove { name }})`.
- The instance does it only while its secrets are unlocked, and answers `ok`.
- Otherwise it answers `error: secrets are locked; unlock them in Brindle`, and the CLI exits 1.
- With no instance running, the CLI prints the same message.

The pipe is already restricted to the user (process R5). The value travels in the request line, and the request's Debug redacts it, as protocol env maps do. An instance from before this change refuses the unknown `secret` kind by name, so the CLI exits 1 with the same "unlock in Brindle" message. A `usage:` answer from this version (a bad name) is passed through in its own words (review N2). The pipe is local and unreleased (process R4; the user's instances only).

### Layers

| Part | Layer | Crate |
|---|---|---|
| Lock model without `StartNeeds`/`Unlocking.waiting`, plus `HoldsSecrets` | pure (`fcis R1`) | brindle `src/secrets/lock.rs` |
| `list` without a prompt, cancellable unlock | platform seam (`ports R4`) | `src/secrets/store/{linux,windows,other}.rs` |
| `held_of` (listing, flag, config, or unknown) | pure (`fcis R1`) | `src/secrets/lock.rs` |
| The saved flag, read and written off the UI thread | seam | `src/secrets/store/held_flag.rs`, written by `main::held_flag` |
| `Secrets` entity: quiet reads, abortable prompt | shell | `src/secrets/mod.rs` |
| Start paths use the quiet read | shell | `src/terminal/start_secrets.rs`, callers |
| `Forward::Secret` parse and answer | pure parse, shell apply | `src/instance.rs` |
| CLI hand-off | shell | `src/secrets/cli.rs` |
| Secrets section disabled while locked | view (`design R5`, existing components) | `src/settings_dialog/secrets*.rs` |

### Design system

| Part | Component (pinned reference) | Difference |
|---|---|---|
| Secrets section's Unlock while locked | Button, https://ui.shadcn.com/docs/components/button | none; existing |
| Disabled Set, Replace, and Delete | Button `disabled` | none |
| Window warning without Unlock when no secrets | existing notice | none |

No new parts.

## Risks / Trade-offs

- **A restore after login, with gnome-keyring locked, starts every tab without secrets.** That is the point: one Unlock click fixes later starts. Running programs keep the environment they started with.
- **On Windows the CLI only works with Brindle running and unlocked.** This was accepted when choosing a CLI that never prompts.
- **Without a flag, Linux guesses from the config (review S5).** Until Brindle has seen the keyring open once, a locked keyring with a secret mapped counts as holding one, so the warning may offer Unlock for a store that holds none; an Unlock then prompts once and saves the flag. With nothing mapped and no flag, no Unlock is offered until a listing of the open store, or the first secret's Save, settles it. A flag another program made stale (a secret deleted outside Brindle) is corrected by the next listing of the open store.
- **A provider that exits between the owner check and the call is started again by the call.** `oo7`'s reads go to the well-known name, so in that instant the bus could activate it. The window is one bus round trip and providers seldom exit mid-session; a restarted owner is reached afresh (its unique name changed). The writes' own calls, to the unique name, can't start one.
- **oo7 may unlock implicitly somewhere.** The Linux task tests every read path against a locked gnome-keyring collection in CI's keyring, and asserts no prompt object is created.
- **Prompt cancellation may not close the OS dialog everywhere.** Decision 4 discards the result anyway. The manual check records each platform's behaviour.

## Migration Plan

Nothing to migrate. Stored secrets and mappings are unchanged.
