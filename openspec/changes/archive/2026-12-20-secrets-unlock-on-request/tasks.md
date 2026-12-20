## 1. Contracts and pure code

- [x] 1.1 `src/secrets/lock.rs`: remove `StartNeeds` and `Unlocking.waiting`. Add `HoldsSecrets(bool)`, carried in the Locked state, not as a loose bool (types R1). `Effect::Prompt` follows only `UnlockAsked`. The warning and the palette offer depend on `holds_secrets`. Unit tests:
  - no event sequence without `UnlockAsked` yields `Prompt`;
  - with no secrets there is no warning and no Unlock offer;
  - `WorkstationLocked` during Unlocking yields `CancelPrompt` and ends Locked as if dismissed.
- [x] 1.2 `src/instance.rs`: parse and print `Forward::Secret(SecretRequest::{Set { name, value }, Remove { name }})`, with a redacting Debug and `SecretName` parsed at the boundary (types R6). Unit tests:
  - round trip;
  - a bad name is `Usage`;
  - Debug shows no value;
  - an old instance's `usage:` reads as locked.
- [x] 1.3 Seam items on every platform module: `has_secrets()` (no prompt), a read that never unlocks (`get_quietly`, which returns `Locked`), and a cancellable unlock (ports R4, R8).

## 2. Platform seams

- [x] 2.1 Linux (`store/linux.rs`):
  - `has_secrets` through `SearchItems` on the application attribute;
  - `get_quietly` checks `Collection::is_locked` first and never calls `unlock`;
  - an unlock whose prompt can be dismissed (`Prompt.Dismiss` where oo7 exposes it; otherwise the result is dropped).

  Real-keyring tests against CI's gnome-keyring with the collection locked: every quiet path creates no prompt object (watch `org.freedesktop.Secret.Prompt` on the private bus), and `Keyring::host()` doesn't unlock on connect.
- [x] 2.2 Windows (`store/windows.rs`):
  - `has_secrets` through `CredEnumerateW("brindle-secret:*")`;
  - `get_quietly` returns `Locked` when no key is held, and never calls `RequestSignAsync`;
  - unlock keeps the `IAsyncOperation` so it can be `Cancel`led.

  Compile and unit tests run by the Windows peer. **No test may call Hello.**
- [x] 2.3 `store/other.rs` and the stand-in. The stand-in gains a "holds no secrets" fixture, and counts prompts, so tests can assert zero.

## 3. Shell

- [x] 3.1 `src/secrets/mod.rs`:
  - starts use the quiet read only;
  - the prompt task is an abortable handle;
  - `session_lock` events cancel it;
  - `has_secrets` is refreshed when the lock is first needed, when the Secrets section opens, and after Set and Delete.
- [x] 3.2 `src/terminal/start_secrets.rs` and callers: drop the wait path, so `ask` becomes `ask_quietly` everywhere. Remove the "waits for secrets to unlock" line.
- [x] 3.3 `src/secrets/cli.rs`:
  - `list` uses `has_secrets`/`list`, which never unlock;
  - `set` and `rm` try the store quietly, then send `Forward::Secret` to the instance, then exit 1 with "secrets are locked; unlock them in Brindle".

  `tests/cli.rs` cases go through the stand-in and a test instance. Assert zero prompts.
- [x] 3.4 Instance side: apply `Forward::Secret` only while unlocked, on the background executor (process R13). Answer `ok` or `error: secrets are locked; unlock them in Brindle`.
- [x] 3.5 Review S5, never search a locked keyring:
  - Linux `list` reads the collection's `Locked` first and searches only an open one; `has_secrets` goes;
  - a saved flag (`store/held_flag.rs`, the state directory's `secrets-held`, one word) is written after each listing, Set, and Delete, through the state files' writer main hands in;
  - pure `lock::held_of` takes a listing, else the flag, else the config's mappings, else `Held::Unknown`, which offers no Unlock;
  - `brindle secret list` on a locked Linux keyring hands `SecretAsk::List` to an unlocked instance (`names:` answer), else exits 1;
  - the section shows a locked store it may not list as `locked-unlisted`.

  Tests: `lock.rs` and `mod.rs` units, the private-bus keyring test (no `SearchItems` while locked), `tests/cli.rs`, `window_tests/settings/secrets.rs`, and e2e `secrets-cli-hand-off`.
- [x] 3.6 A provider the bus could start isn't started until Unlock: on Linux every call but the unlock asks the bus for the Secret Service's owner first (`GetNameOwner`) and calls nothing with none, which reads as a locked store, not listed; the writes' raw calls go to the owner's unique name; the unlock starts the provider (`StartServiceByName`).

  Tests: a private bus that can start gnome-keyring (`PrivateBus::start_activating`): the quiet calls don't start it, and the unlock does.

## 4. UI

- [x] 4.1 Secrets section (`src/settings_dialog/secrets*.rs`, Button from brindle-ui, design R1):
  - while locked with secrets held, Set, Replace, and Delete are disabled and Unlock is shown;
  - first-secret Save prompts;
  - a write that finds the store provider-locked fails in the form without a prompt.

  GPUI window tests in `window_tests/settings/secrets.rs`.
- [x] 4.2 Window warning and palette: no warning and no Unlock offer while no secrets are held. Window tests in `window_tests/secrets.rs`.

## 5. End-to-end, docs, and manual checks

- [x] 5.1 Rework e2e `secrets-locked-restore`: a restore with a locked stand-in starts every tab, the stand-in records zero prompts, and the warning offers Unlock. Add `secrets-none-set`: a locked, empty store gives no warning.
- [x] 5.2 README, `docs/code-map.md` (secrets entry), and `docs/reference/debug-hooks.md` if the stand-in's prompt count is dumped.
- [x] 5.3 Replace the Windows Hello and gnome-keyring entries in `docs/manual-checks/README.md`:
  - restore and Win+L never prompt;
  - Unlock prompts once;
  - Win+L during the Hello dialog closes it;
  - `brindle secret set` with Brindle locked exits 1 without a prompt, and with Brindle unlocked it stores.
- [x] 5.4 Update `~/.cache/claude-tasks/brindle/secrets/QUEUE.md` to the new manual list.
