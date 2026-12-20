# Design

## Context

Today a program's environment comes from `session_env::child_env(profile)`: Brindle's terminal variables plus the profile's `env` table. That environment travels in the start request (`SPAWN`, `SpawnAgent`, `AgentRestart`, the relay's request) to the terminal server, local or remote. The server adds nothing and keeps nothing on disk: the `env` maps live only in the server's memory, and the client sends them afresh with each restart. So secrets fit in at one place, where Brindle builds a start's environment. No protocol has to change.

The exploration settled these decisions with the user (2026-12-19):
- the OS store;
- per-scope `secrets` tables;
- one global lock;
- waiting starts with one prompt;
- a dismissed prompt or no store starts programs without their secrets, with a window warning, an Unlock action and a palette command;
- an unlock lasts the run and ends at a workstation lock;
- a settings section and a stdin-only CLI.

Settings move to a tab first (`settings-in-a-tab`).

## Goals / Non-Goals

**Goals:**
- No secret value in any file Brindle writes, any log or any dump. Brindle offers no way to show a value.
- Values reach only the programs whose global, remote or profile mappings name them, local or remote.
- On Windows, reading a value needs Windows Hello.
- One prompt per unlock, whatever the number of waiting starts and windows.

**Non-Goals:**
- Hiding a value from the program that receives it, or from other processes running as the user once a program holds it (`/proc/<pid>/environ`, a debugger). The threat is values found at rest.
- A Brindle-owned vault, a master passphrase, or a fallback store when no OS store exists.
- Secrets in files, command arguments or anything besides environment variables.
- Plain `env` tables at the global or remote scope. Only `secrets` gets those scopes.
- Syncing secrets between machines.

## Decisions

### 1. Layers

| Part | Kind | Where |
|---|---|---|
| Mapping types (`EnvVar`, `SecretName`), parsing and validation | pure | `src/secrets/names.rs` |
| Scope merge: global → remote → profile into a `StartEnv { plain, wanted: Vec<(EnvVar, SecretName)> }` | pure | `src/secrets/plan.rs`, called by `session_env` |
| Lock model: the state, its events and its effects | pure, GPUI-free | `src/secrets/lock.rs` |
| Resolution outcome: `wanted` plus looked-up values give env additions plus `Vec<Unset>` | pure | `src/secrets/plan.rs` |
| Notice texts for a terminal's notice line, a zone note and the window warning | pure | `src/secrets/notices.rs` |
| Store access (list, get, set, delete, unlock, is-available) | platform seam | `src/secrets/store.rs` with `store/linux.rs`, `store/windows.rs` and `store/other.rs` |
| Workstation-lock events | platform seam | `src/secrets/session_lock.rs` with `linux.rs`, `windows.rs` and `other.rs` |
| `Secrets` global entity: owns the lock model, runs store calls off the UI thread, queues waiting starts, applies effects | shell | `src/secrets/mod.rs` |
| Start paths wait for resolution, then send | shell | the terminal start (`terminal/mod.rs`), the relay request (`server/client/relay.rs`), agent spawn and restart, through one helper, `terminal/start_secrets.rs` (band 5), which terminal and agent share. A terminal's and an agent's spawn wait on the session's thread; an agent's restart and Continue conversation resolve on the UI side (`ask_here`) and send once the answer comes, since a restart is a message on a live connection and nothing on the UI thread blocks. An Antigravity limit reader resolves on the UI side too, without a prompt (decision 7) |
| Secrets section and editor fields | UI | `src/settings_dialog/secrets.rs`, `profiles.rs`, `remotes.rs` |
| `brindle secret …` | shell | CLI parse in `main.rs`; it calls the store seam directly, with no GPUI window |

Everything lives in the `brindle` crate. No crate gets a new reference, and `brindle-remote-protocol` gets only a `Debug` impl (decision 6). Rules: `fcis R1`–`R3` (decisions pure, `now` and values passed in), `ports R4`–`R9` (two seams, platform types inside them), and `process R13` (store calls run on the background executor, never in `render`).

### 2. Types

```rust
pub enum LockState {
    Locked,
    Unlocking { waiting: Vec<StartId> },    // one prompt is showing
    Refused(UnlockFailure),                 // locked after a dismissed or failed prompt
    Unlocked,
    Unavailable(Unavailable),
}
pub enum Unavailable { NoSecretService, NoWindowsHello, StoreFailed(String), Unsupported }
pub enum LockEvent {
    StartNeeds(StartId), UnlockAsked, UnlockSucceeded, UnlockFailed(UnlockFailure),
    NoStore(Unavailable),                   // the check or an unlock found no store
    StoreFound,                             // a check without a prompt found one
    RecheckAsked,                           // the Secrets section opened
    StoreLocked { waiting: Vec<StartId>, again: Vec<StartId> },  // a read found the store locked
    WorkstationLocked,
}
pub enum UnlockFailure { Dismissed, Failed(String) }
pub enum Effect {
    ShowPrompt, Recheck, Release(Vec<StartId>), ReleaseWithout(Vec<StartId>, UnsetReason),
    Warn(WindowWarning), ClearWarning,
}
pub enum UnsetReason { Locked, Unavailable(Unavailable), NotInStore, Unreadable(String) }
pub struct Unset { var: EnvVar, secret: SecretName, reason: UnsetReason }
```

- **`Refused`** is a sub-state of locked, so the spec's four states still hold. It keeps the warning's Unlock path apart from the first launch's `Locked`: while refused, a start goes without its secrets at once, and only an asked unlock (the warning's Unlock, the palette's Unlock Secrets) prompts again.
- **`NoStore`** moves to `Unavailable`, releasing any waiting starts without their secrets with the warning.
- **`Unreadable`** is a secret the store holds but couldn't give: a Windows value the Hello key no longer decrypts ("re-set it"), a Linux value that isn't UTF-8, or the store's own failure. A store found locked is never `Unreadable` (below).

**A store locked behind the lock's back.** The provider may lock its collection with no logind `Lock` (KeePassXC's idle lock, the person in Seahorse, a locker that never tells logind), and Windows may forget its key while a prompt's unlock finishes. A read that then finds the store locked is `StoreLocked`, never an unreadable secret: the lock goes back to locked, the starts whose reads found it locked wait again, and one prompt shows (`Unlocking`). With no start waiting (the settings found it), the lock is merely `Locked`, with no prompt, and Unlock works. A start waits once for this: if its reads find the store locked again right after the unlock, it goes without (`again`), so a store that says it is open while refusing reads can't prompt forever. A read that may not prompt (decision 7, limit readers) finding it locked tells the lock the same way.

**A store that isn't there for a reason that can pass** (`Unavailable::passes`: no Secret Service, no Hello, a store failure) is checked again on demand, not frozen for the run: the next start that needs a secret (through the prompt, which finds the store or says why not), the warning's Unlock, the palette's Unlock Secrets (offered for these reasons) and the Secrets section opening (`RecheckAsked`, a check without a prompt: `StoreFound` moves to `Locked`). `Unsupported` never passes.

Invalid states these rule out:
- **Two prompts at once:** `Unlocking` is the only state that shows one, and `StartNeeds` or `StoreLocked` while `Unlocking` joins its list.
- **A waiting start with nobody prompting:** starts wait only inside `Unlocking`.
- **An unlock left over after the workstation locks:** `WorkstationLocked` always moves to `Locked` (while a prompt shows, it still answers; decision 5).
- **Unlocked with no key, for good:** a read that finds the store locked moves the lock out of `Unlocked`.
- **A value in a type that prints:** values are a `SecretValue(Zeroizing<String>)` with a redacting `Debug` and no `Display`. They leave that type only at the point the start environment is built.

Each state handles every event, with no `_ =>` arm (`railway R3`). Unit tests in `lock.rs` cover each transition, and the mappings from the store's answers (`unlock_event`, `check_event`, `store_locked`, `waiter_answer`; `plan::lookup` and `plan::answer`) are pure functions there and in `plan.rs`. The settings section's view of the lock (`secrets_model::store_sync`, `after_listing`) is pure too. The first launch is `Locked` (or `Unavailable` after the seam's availability check), and a `Locked` instance with no start that needs a secret shows no prompt.

### 3. Linux store

The Linux store uses `oo7` at the version and features `gpui_platform_linux` already builds (0.7.3), through `Keyring::host()`. That is the D-Bus Secret Service only: never `Keyring::new()`, whose sandbox path falls back to a file keyring.
- **Items:** label `Brindle secret <name>`, attributes `application=brindle`, `brindle-secret=<name>`, in the default collection.
- **List:** `search_items(application=brindle)` and read the attribute. It reads no values.
- **Unlock:** `Keyring::unlock()`, so the Secret Service `Unlock` call and its prompt object come from whichever provider owns `org.freedesktop.secrets`.
- **Availability:** the check asks the session bus only, `NameHasOwner` and then `ListActivatableNames` for `org.freedesktop.secrets`. It never reaches the keyring, so it makes no collection (oo7's `Keyring::host()` would create a `default` one where none exists, and its provider would prompt at launch) and activates no provider. The keyring is reached only by an unlock, a list, a read, a write or a delete.
- **Failures:** no owner of the name, and none activatable, gives `Unavailable(NoSecretService)`, and a dismissed prompt gives `UnlockFailure::Dismissed`. A value that isn't UTF-8 is unreadable, never silently changed. A locked collection when reading is `StoreLocked` (decision 2).
- **"Unlocked" on Linux means Brindle's gate is open.** When the collection is already open (PAM at login), unlocking returns at once and no prompt shows. After a workstation lock Brindle asks the store again, and the provider decides whether that prompts: gnome-keyring keeps the login collection open by default, so no prompt shows and the start gets its secret.

### 4. Windows store

- **Key:**
  - `KeyCredentialManager::IsSupportedAsync` is the availability check; only its `false` is `Unavailable(NoWindowsHello)`. Cancelling the Hello dialog, or choosing another sign-in option there (`UserPrefersPassword`), is a dismissal: Hello is set up, the person declined it this time.
  - The unlock makes the key when there is none, `RequestCreateAsync("Brindle secrets", FailIfExists)`; otherwise `OpenAsync`. A first `set` unlocks first, so it is the same moment, and so is a first `brindle secret list`.
  - Unlock is `RequestSignAsync(challenge)`, with the fixed challenge `brindle-secrets/v1`. It signs with RSASSA-PKCS1-v1_5 and SHA-256, as Microsoft documents ("Windows Hello", Implementing Windows Hello), and those signatures are deterministic, so the same key always signs it to the same bytes. It signs once: no self-check signs twice.
  - **Prompts:** an unlock is one Hello prompt. The first one, which also makes the key, may show two, since `RequestCreateAsync` verifies the person and so does the sign; the API has no way to make a key and sign in one verification. The Windows peer confirms the count.
  - The AES-256 key is the SHA-256 of the signature, derived through CNG (`BCryptHash`).
  - The derived key is held in `Zeroizing` memory until the run ends or the workstation locks.
- **Values:** AES-256-GCM through CNG (`BCryptEncrypt` with `BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO`), with a fresh 12-byte nonce from `getrandom` per write, and the target and blob version as associated data, so a blob copied under another name fails to authenticate. The blob is `version(1) | nonce(12) | ciphertext | tag(16)`, stored with `CredWriteW` under the target `brindle-secret:<name>`, generic and `CRED_PERSIST_LOCAL_MACHINE`.
- **List:** `CredEnumerateW("brindle-secret:*")`. The API needs no unlock to list, but `brindle secret list` and `rm` still unlock, as the `command-line` spec requires.
- **Key loss:** a blob that fails to authenticate (Hello key recreated after a PIN reset) is `Unreadable`, "re-set it". A blob of a newer layout version says it was written by a newer Brindle, so an older one doesn't invite a re-set that loses it. An empty credential (another tool's, with a null blob) is read as no blob, never a slice of a null pointer. Nothing here panics (`railway R5`).
- **Dependencies:** new `windows` 0.61 features `Security_Credentials`, `Storage_Streams`, `Win32_Security_Credentials`, `Win32_Security_Cryptography` and `Win32_System_RemoteDesktop`. No new crates.

Why not GPUI's `write_credentials`: it can't list, it labels every Linux item `zed-github-account`, and on Windows it is plain DPAPI with no Hello.

### 5. Workstation lock

- **Linux:** subscribe to systemd-logind's `org.freedesktop.login1.Session` `Lock` signal and its `LockedHint` property for the current session, over the `zbus` 5 connection Brindle already has. Without logind there's no event, and the unlock lasts the run.
- **Windows:** `WTSRegisterSessionNotification` on a message-only window owned by the seam's thread, using `WTS_SESSION_LOCK`.
- **Either way:** the seam sends `WorkstationLocked` to the entity, which runs the store's `forget` (Windows wipes the derived key; Linux has nothing to forget) and moves to `Locked`. Forget and unlock run in the order asked: the next unlock waits for the last forget, so it never returns a key the lock is about to wipe. A lock that lands while a prompt's unlock is under way wipes what it derived; the prompt still releases its starts, whose reads then find the store locked and ask again (decision 2).
- **What the next start sees:** on Windows, Hello again. On Linux, Brindle asks the store again and the provider decides whether to prompt: the Linux store's own collection lock is the provider's. logind's `Lock` and `LockedHint` may both report one lock; the second is harmless (`Locked` stays `Locked`), and isn't filtered, since a locker that never sends `Unlock` would then hide the next lock.

### 6. Redacting environments in debug output

`remote-protocol`'s start messages derive `Debug` over `env: BTreeMap<String, String>`. Their `Debug` changes to print the keys only, through a hand-written `Debug` on those structs or a `#[serde(transparent)]` newtype `Env`. Either way the serialized form stays a JSON object of strings, so the wire bytes are unchanged and no protocol version is needed (`process R4`). A transcript test pins that the bytes are identical, and a unit test pins that `{:?}` has no value. The server's restart store and `endpoint_env` logs then redact on their own. The app's own request types one hop earlier (`AgentSpawnRequest`, `AgentRestartRequest`), which hold resolved values once filled in, get the same hand-written `Debug`.

### 7. Waiting starts

- **A start that needs a secret** asks the entity: `resolve(StartEnv) -> Task<Resolved { env, unset }>`.
- **The tab or zone exists at once.** A terminal shows the notice line "Waiting for secrets to unlock". An agent zone shows a note in its starting state. When resolved, the start request is sent with `env` merged over the plain environment, and each `Unset` becomes a notice line or zone note (`railway R1`: shown on the tab it belongs to).
- **A start with no `wanted` entries** skips the entity and sends at once, as today.
- **Closing a waiting tab** drops its start, and the entity's `Release` ignores unknown `StartId`s.
- **Agent restarts and Continue conversation** resolve again: they rebuild `StartEnv` from the current config.
- **An unset variable is removed from the start's environment,** so a value the program would inherit from Brindle's own environment doesn't stand in for the secret. That holds for local starts. On a relay connection the request's environment is laid over the endpoint's own, and the protocol has no way to unset a variable there, so an unset variable that the endpoint itself exports keeps the endpoint's value. Unsetting it would be a new negotiated protocol version (`process R4`); it is left as is.
- **Antigravity limit readers** are programs Brindle starts under a profile (`QUOTA_READ`'s readers), so they get the profile's secrets like any start, with the usual unset handling. Nobody asked for them by hand, so they never prompt: while secrets are locked, refused or unavailable they run without them (`Secrets::resolve_quietly`, `lock::quiet_read`).

### 8. Terminal server

Nothing changes in the server. A **core restart** or an **upgrade** keeps running programs' environments in their holders, as today. A **Brindle crash** loses the derived key and the lock state, so the next launch starts `Locked`. Reattached sessions keep their environments, and only new starts resolve (`process R1`–`R3`, `R12`).

### 9. CLI

- **Running:** `brindle secret set|rm|list` is parsed before any instance hand-off and runs the seam on a small blocking executor without a GPUI app. On Windows, Hello's dialog shows without an owner window.
- **Input:** `set` refuses a TTY or empty stdin (`std::io::IsTerminal`), reads to EOF and drops one trailing `\n` or `\r\n`.
- **Exit codes:** usage errors exit 2, store failures 1. An error never quotes a word that may be a value: an extra argument is refused without naming it.
- **Unlock:** `set`, `rm` and `list` unlock the store first, on Windows too, where the API lists without the key (decision 4).
- **Running instance:** the CLI doesn't tell a running instance. The instance lists the store again when the Secrets section opens, and values are looked up at each start anyway.

### 10. Test stand-in

- **Variable:** `BRINDLE_TEST_SECRET_STORE=<file>` replaces the store seam in builds that honour `BRINDLE_TEST_*` fault switches. It is listed by `--list-fault-switches` and never honoured in a release build (`ports R10`).
- **What it holds:** a JSON fixture with the availability, the lock, what the next prompt does (accept or dismiss), and name → value pairs.
- **Writes:** writes go to an in-memory copy, never back to the file.
- **Workstation lock:** an `--action` debug step, `SimulateWorkstationLock`, in the same builds.
- **Unit tests:** they use a constructor argument, and never the variable.

### Design system

| Part | Follows (pinned reference) | Differences |
|---|---|---|
| Secrets section list | `Item` rows as in the Remotes section, https://ui.shadcn.com/docs/components/item | none |
| "missing" marker | `Badge::destructive`, https://ui.shadcn.com/docs/components/badge | none |
| Set / Replace form | `Dialog` with `Field` rows, https://ui.shadcn.com/docs/components/dialog | none |
| Masked value field | `Input` with `type="password"`, https://ui.shadcn.com/docs/components/input | **approved gap (G-S1, `env-secrets`, approved 2026-12-19):** brindle-ui's text input gains a masked mode matching shadcn's `Input type="password"`: it paints `•` per grapheme (segmented approximately, with no segmentation crate), refuses copy and cut, keeps paste and IME commit, hands an input method only the text being composed, is a password input to assistive technology, and has no reveal control. |
| Delete confirmation | `AlertDialog` (as `ui-alert-dialog`), https://ui.shadcn.com/docs/components/alert-dialog | **difference until `ui-alert-dialog` lands:** brindle-ui has no `AlertDialog` yet (that change is proposal-only), so it is a `Dialog` with Cancel focused first, as the close and link confirmations are. Follow-up: swap it for `AlertDialog` when `ui-alert-dialog` lands. |
| Secrets field in the editors and "Global mappings" | the existing Environment `Field` | none |
| Window warning with Unlock | `Alert` with an action, https://ui.shadcn.com/docs/components/alert, shown as the window notices are | none |
| "Unlock Secrets" | a `Command` item, https://ui.shadcn.com/docs/components/command | none |

The user approved G-S1 on 2026-12-19 (`design R8`). It is recorded in `ui/README.md`'s gap list when built.

## Risks / Trade-offs

- **[Hello prompt behind the window]** A desktop app's `RequestSignAsync` may show its dialog without focus. → Check it on the Windows peer early. If needed, call `UserConsentVerifierInterop::RequestVerificationForWindowAsync` with Brindle's HWND first, so focus is right, then sign.
- **[Deterministic signatures]** The design relies on PKCS#1 v1.5 signatures being deterministic, which Microsoft documents for `RequestSignAsync`. → No self-check: one would cost a second Hello prompt on first use. Should signatures ever differ, every value reads as `Unreadable` ("re-set it"), not a panic.
- **[Two Hello prompts the first time]** Making the key and signing may each verify the person. → Accepted as a one-time cost; the Windows peer confirms the count.
- **[Remote variable case]** A remote start compares variable names case-sensitively, since Brindle doesn't know a remote endpoint's platform. A Windows endpoint given `key` and `KEY` from two scopes gets both. → Accepted; local starts on Windows ignore case.
- **[Hello key reset loses secrets]** → The note says to re-set them, and `secret list` still lists their names.
- **[Wire `Debug` change misses a path]** → A test in `remote-protocol` formats every message that carries an environment.
- **[Making the terminal start asynchronous]** is the largest change in the shell. → Starts without secrets keep today's synchronous path, and the waiting path gets view and Workspace tests.
- **[oo7 on zbus 6 beside Brindle's zbus 5]** Both are already built for gpui, so this adds no compile cost, but two D-Bus connections are open. → Accepted.
- **[Linux has no Hello equivalent]** → Accepted with the user: Linux relies on the keyring's own lock.

## Migration Plan

Additive config keys, so existing configs behave as before. Nothing is migrated: users move values from `env` into the store themselves. The README shows `pass show x | brindle secret set x` and the mapping.

## Open Questions

None.
