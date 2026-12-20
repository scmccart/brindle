# Proposal

**Depends on:** `env-secrets` (archived; this changes when its unlock prompt may appear).
**Next:** nothing depends on it.

## Why

`env-secrets` has any start that needs a secret ask for an unlock while the store is locked. A start isn't always the user's doing: session restore at launch, a remote reconnecting, an agent restarting. Each can bring up the keyring's prompt or the Windows Hello dialog with nobody at the machine, or while the workstation is locked. The `brindle secret` subcommand asks too, so any script or agent that runs it shows the prompt. On Dec 19 an agent ran `brindle secret list` on Windows and raised Hello with the user away.

An authentication prompt nobody asked for trains people to answer prompts they didn't expect. It also stacks up failed attempts while the screen is locked. The user's rule: the unlock prompt appears only when they have secrets set, and only when they try to unlock Brindle by interacting with it.

## What Changes

- **Starts never ask for an unlock.**
  - Covered: every terminal, agent, split, restart, restore, reconnect, Continue conversation, and limit read.
  - A start reads the store only when it can do so without a prompt: the Linux provider's collection is already open, or Brindle holds the Windows key from an earlier unlock.
  - Otherwise the start goes ahead without its secrets and says so, as a failed unlock does today.
  - Nothing waits for an unlock any more. **BREAKING:** this removes the "waits for secrets to unlock" state.
- **The only prompts follow the user's own action in Brindle.** These are:
  - the window warning's Unlock;
  - the palette's Unlock Secrets;
  - the Secrets section's Unlock;
  - saving the first secret in an empty store, which has to open the store to write it.
- **Unlock is offered only when the store holds a Brindle secret.** Windows lists Brindle secret names without a prompt. Linux never searches a locked keyring, since a provider may answer a search with its own unlock window: it reads a saved flag from the last listing of the open store, and with none, whether the config maps a secret. With none set, mappings report the secret as missing, and there is no warning and no Unlock.
- **A workstation lock ends an unlock and cancels a prompt that is showing.** The result counts as a dismissed unlock.
- **The Secrets section no longer unlocks on Save or Delete.** While locked, Set, Replace, and Delete are disabled behind the section's Unlock. The one exception is the first secret in an empty store.
- **`brindle secret` never prompts.**
  - `list` reads names without unlocking. On a locked Linux keyring it goes through the running Brindle as `set` and `rm` do.
  - `set` and `rm` use the store directly when it is open. Otherwise they go through the running Brindle while its secrets are unlocked.
  - Otherwise they exit 1 with "secrets are locked; unlock them in Brindle". **BREAKING** for scripts that relied on the CLI prompting.

## Capabilities

### Modified Capabilities

- `secrets`: starts never ask for an unlock. Unlock happens only when asked, and only with secrets set. A workstation lock cancels a prompt.
- `command-palette`: Unlock Secrets is offered only when the store holds a Brindle secret.
- `settings-dialog`: Save and Delete no longer unlock; the section's Unlock does.
- `command-line`: the `secret` subcommand never prompts, and hands `set` and `rm` to an unlocked running instance.

## Impact

- `src/secrets/` (lock model, `mod.rs`, store seams, CLI)
- `src/terminal/start_secrets.rs` and the start paths that waited
- `src/settings_dialog/secrets*.rs`
- `src/instance.rs`: a new request kind for `secret set`, `secret rm` and `secret list`
- the state directory: a `secrets-held` flag file (one word, no names or values)
- `src/secrets/session_lock/*`, reused unchanged: the lock signal it reports now also cancels a showing prompt
- e2e `secrets-locked-restore`
- `docs/manual-checks/README.md`
- `README.md`
