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

### 3. "The store holds a Brindle secret" without a prompt (seam)

`OsStore::has_secrets() -> Result<bool, StoreError>` is added to every platform module (ports R4, R8):
- **Linux:** `SearchItems` on the application attribute. The Secret Service returns locked items' paths and attributes without unlocking. The current `list` already does this, but runs inside `with` → `reach`, which only connects. Verify that `oo7::Keyring::host()` doesn't unlock on connect (a task).
- **Windows:** `CredEnumerateW` with filter `brindle-secret:*`. Credential Manager needs no Hello.
- **Other platforms:** `false`.

The lock model gets `HoldsSecrets(bool)` and keeps it. `WindowWarning` and the palette's offer read it. With no secrets, the warning is not shown and Unlock is not offered (types R1: `Locked { holds_secrets }` is not a separate bool beside the state). The check runs when the lock is first needed, when the Secrets section opens, and after each Set and Delete.

### 4. A workstation lock cancels a showing prompt (seam)

`WorkstationLocked` already forgets the key. While a prompt shows, it now also cancels it:
- **Windows:** `IAsyncOperation::Cancel` on the `RequestSignAsync` or `RequestCreateAsync` operation.
- **Linux:** `org.freedesktop.Secret.Prompt.Dismiss` on the prompt object, where oo7 exposes it. Otherwise Brindle drops the result when it comes, and the outcome counts as dismissed.

The prompt task is held as an abortable handle in `Secrets`, and the outcome is `UnlockFailed(Dismissed)`. A task verifies, on each platform, that cancelling closes the dialog. Where the platform can't close it, the manual check records that, and the result is still discarded.

### 5. The Secrets section stops unlocking on write (shell)

While locked, Set, Replace, and Delete are disabled, and the section shows Unlock. Save of a first secret into an empty store is the one write that prompts. It is the user's own action in the window, and the store can't be opened for it any other way. A write that finds the store locked by its provider fails with "secrets are locked" and keeps the form open. It no longer asks again.

### 6. The CLI never prompts; set and rm hand off to an unlocked instance

`brindle secret list` lists names with the no-prompt listing in decision 3.

`set` and `rm` first try the store without a prompt:
- **Linux:** an open collection.
- **Windows:** never, since a new process has no key.

If that can't be done, they send the running instance a new request over the existing single-instance pipe: `Forward::Secret(SecretRequest::{Set { name, value }, Remove { name }})`.
- The instance does it only while its secrets are unlocked, and answers `ok`.
- Otherwise it answers `error: secrets are locked; unlock them in Brindle`, and the CLI exits 1.
- With no instance running, the CLI prints the same message.

The pipe is already restricted to the user (process R5). The value travels in the request line, and the request's Debug redacts it, as protocol env maps do. An instance from before this change answers `usage:` to an unknown request, so the CLI exits 1 with the same "unlock in Brindle" message. The pipe is local and unreleased (process R4; the user's instances only).

### Layers

| Part | Layer | Crate |
|---|---|---|
| Lock model without `StartNeeds`/`Unlocking.waiting`, plus `HoldsSecrets` | pure (`fcis R1`) | brindle `src/secrets/lock.rs` |
| `has_secrets`, cancellable unlock | platform seam (`ports R4`) | `src/secrets/store/{linux,windows,other}.rs` |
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
- **oo7 may unlock implicitly somewhere.** The Linux task tests every read path against a locked gnome-keyring collection in CI's keyring, and asserts no prompt object is created.
- **Prompt cancellation may not close the OS dialog everywhere.** Decision 4 discards the result anyway. The manual check records each platform's behaviour.

## Migration Plan

Nothing to migrate. Stored secrets and mappings are unchanged.
