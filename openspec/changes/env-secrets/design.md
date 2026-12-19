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
| Start paths wait for resolution, then send | shell | the terminal start (`terminal/mod.rs`), the relay request (`server/client/relay.rs`), agent spawn and restart |
| Secrets section and editor fields | UI | `src/settings_dialog/secrets.rs`, `profiles.rs`, `remotes.rs` |
| `brindle secret …` | shell | CLI parse in `main.rs`; it calls the store seam directly, with no GPUI window |

Everything lives in the `brindle` crate. No crate gets a new reference, and `brindle-remote-protocol` gets only a `Debug` impl (decision 6). Rules: `fcis R1`–`R3` (decisions pure, `now` and values passed in), `ports R4`–`R9` (two seams, platform types inside them), and `process R13` (store calls run on the background executor, never in `render`).

### 2. Types

```rust
pub enum LockState {
    Locked,
    Unlocking { waiting: Vec<StartId> },    // one prompt is showing
    Unlocked,
    Unavailable(Unavailable),
}
pub enum Unavailable { NoSecretService, NoWindowsHello, StoreFailed(String), Unsupported }
pub enum LockEvent { StartNeeds(StartId), UnlockAsked, UnlockSucceeded, UnlockFailed(UnlockFailure), WorkstationLocked }
pub enum UnlockFailure { Dismissed, Failed(String) }
pub enum Effect { ShowPrompt, Release(Vec<StartId>), ReleaseWithout(Vec<StartId>, UnsetReason), Warn(WindowWarning), ClearWarning }
pub enum UnsetReason { Locked, Unavailable(Unavailable), NotInStore }
pub struct Unset { var: EnvVar, secret: SecretName, reason: UnsetReason }
```

Invalid states these rule out:
- **Two prompts at once:** `Unlocking` is the only state that shows one, and `StartNeeds` while `Unlocking` joins its list.
- **A waiting start with nobody prompting:** starts wait only inside `Unlocking`.
- **An unlock left over after the workstation locks:** `WorkstationLocked` always moves to `Locked`.
- **A value in a type that prints:** values are a `SecretValue(Zeroizing<String>)` with a redacting `Debug` and no `Display`. They leave that type only at the point the start environment is built.

Each state handles every event, with no `_ =>` arm (`railway R3`). Unit tests in `lock.rs` cover each transition. The first launch is `Locked` (or `Unavailable` after the seam's availability check), and a `Locked` instance with no start that needs a secret shows no prompt.

### 3. Linux store

The Linux store uses `oo7` at the version and features `gpui_platform_linux` already builds (0.7.3), through `Keyring::host()`. That is the D-Bus Secret Service only: never `Keyring::new()`, whose sandbox path falls back to a file keyring.
- **Items:** label `Brindle secret <name>`, attributes `application=brindle`, `brindle-secret=<name>`, in the default collection.
- **List:** `search_items(application=brindle)` and read the attribute. It reads no values.
- **Unlock:** `Keyring::unlock()`, so the Secret Service `Unlock` call and its prompt object come from whichever provider owns `org.freedesktop.secrets`.
- **Failures:** no owner of the name gives `Unavailable(NoSecretService)`, and a dismissed prompt gives `UnlockFailure::Dismissed`.
- **"Unlocked" on Linux means Brindle's gate is open.** When the collection is already open (PAM at login), unlocking returns at once and no prompt shows.

### 4. Windows store

- **Key:**
  - `KeyCredentialManager::IsSupportedAsync` is the availability check; without it, `Unavailable(NoWindowsHello)`.
  - On the first set, `RequestCreateAsync("Brindle secrets", FailIfExists)`. Later, `OpenAsync`.
  - Unlock is `RequestSignAsync(challenge)`, with the fixed challenge `brindle-secrets/v1`. RSASSA-PKCS1-v1_5 signatures are deterministic, so the same key always signs it to the same bytes.
  - The AES-256 key is the SHA-256 of the signature, derived through CNG (`BCryptHash`).
  - The derived key is held in `Zeroizing` memory until the run ends or the workstation locks.
- **Values:** AES-256-GCM through CNG (`BCryptEncrypt` with `BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO`), with a fresh 12-byte nonce from `getrandom` per write. The blob is `version(1) | nonce(12) | ciphertext | tag(16)`, stored with `CredWriteW` under the target `brindle-secret:<name>`, generic and `CRED_PERSIST_LOCAL_MACHINE`.
- **List:** `CredEnumerateW("brindle-secret:*")`.
- **Key loss:** a blob that fails to authenticate (Hello key recreated after a PIN reset) is `NotInStore` with its own note, "re-set it". It is never a panic (`railway R5`).
- **Dependencies:** new `windows` 0.61 features `Security_Credentials`, `Storage_Streams`, `Win32_Security_Credentials`, `Win32_Security_Cryptography` and `Win32_System_RemoteDesktop`. No new crates.

Why not GPUI's `write_credentials`: it can't list, it labels every Linux item `zed-github-account`, and on Windows it is plain DPAPI with no Hello.

### 5. Workstation lock

- **Linux:** subscribe to systemd-logind's `org.freedesktop.login1.Session` `Lock` signal and its `LockedHint` property for the current session, over the `zbus` 5 connection Brindle already has. Without logind there's no event, and the unlock lasts the run.
- **Windows:** `WTSRegisterSessionNotification` on a message-only window owned by the seam's thread, using `WTS_SESSION_LOCK`.
- **Either way:** the seam sends `WorkstationLocked` to the entity. The Linux store's own collection lock is left to the provider.

### 6. Redacting environments in debug output

`remote-protocol`'s start messages derive `Debug` over `env: BTreeMap<String, String>`. Their `Debug` changes to print the keys only, through a hand-written `Debug` on those structs or a `#[serde(transparent)]` newtype `Env`. Either way the serialized form stays a JSON object of strings, so the wire bytes are unchanged and no protocol version is needed (`process R4`). A transcript test pins that the bytes are identical, and a unit test pins that `{:?}` has no value. The server's restart store and `endpoint_env` logs then redact on their own.

### 7. Waiting starts

- **A start that needs a secret** asks the entity: `resolve(StartEnv) -> Task<Resolved { env, unset }>`.
- **The tab or zone exists at once.** A terminal shows the notice line "Waiting for secrets to unlock". An agent zone shows a note in its starting state. When resolved, the start request is sent with `env` merged over the plain environment, and each `Unset` becomes a notice line or zone note (`railway R1`: shown on the tab it belongs to).
- **A start with no `wanted` entries** skips the entity and sends at once, as today.
- **Closing a waiting tab** drops its start, and the entity's `Release` ignores unknown `StartId`s.
- **Agent restarts and Continue conversation** resolve again: they rebuild `StartEnv` from the current config.

### 8. Terminal server

Nothing changes in the server. A **core restart** or an **upgrade** keeps running programs' environments in their holders, as today. A **Brindle crash** loses the derived key and the lock state, so the next launch starts `Locked`. Reattached sessions keep their environments, and only new starts resolve (`process R1`–`R3`, `R12`).

### 9. CLI

- **Running:** `brindle secret set|rm|list` is parsed before any instance hand-off and runs the seam on a small blocking executor without a GPUI app. On Windows, Hello's dialog shows without an owner window.
- **Input:** `set` refuses a TTY or empty stdin (`std::io::IsTerminal`), reads to EOF and drops one trailing `\n` or `\r\n`.
- **Exit codes:** usage errors exit 2, store failures 1.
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
| Masked value field | `Input` with `type="password"`, https://ui.shadcn.com/docs/components/input | **gap to approve (G-S1):** brindle-ui's text input has no masked mode. It needs a masked mode that paints `•` per grapheme, refuses copy and cut, keeps paste and IME commit, and has no reveal control (shadcn's password input has none either). |
| Delete confirmation | `AlertDialog` (as `ui-alert-dialog`), https://ui.shadcn.com/docs/components/alert-dialog | none |
| Secrets field in the editors and "Global mappings" | the existing Environment `Field` | none |
| Window warning with Unlock | `Alert` with an action, https://ui.shadcn.com/docs/components/alert, shown as the window notices are | none |
| "Unlock Secrets" | a `Command` item, https://ui.shadcn.com/docs/components/command | none |

G-S1 is listed for the user and isn't built until answered (`design R8`).

## Risks / Trade-offs

- **[Hello prompt behind the window]** A desktop app's `RequestSignAsync` may show its dialog without focus. → Check it on the Windows peer early. If needed, call `UserConsentVerifierInterop::RequestVerificationForWindowAsync` with Brindle's HWND first, so focus is right, then sign.
- **[Deterministic signatures]** The design relies on PKCS#1 v1.5 signatures being deterministic, which the docs state. → A self-check at key creation signs twice and refuses (`StoreFailed`) when the two differ.
- **[Hello key reset loses secrets]** → The note says to re-set them, and `secret list` still lists their names.
- **[Wire `Debug` change misses a path]** → A test in `remote-protocol` formats every message that carries an environment.
- **[Making the terminal start asynchronous]** is the largest change in the shell. → Starts without secrets keep today's synchronous path, and the waiting path gets view and Workspace tests.
- **[oo7 on zbus 6 beside Brindle's zbus 5]** Both are already built for gpui, so this adds no compile cost, but two D-Bus connections are open. → Accepted.
- **[Linux has no Hello equivalent]** → Accepted with the user: Linux relies on the keyring's own lock.

## Migration Plan

Additive config keys, so existing configs behave as before. Nothing is migrated: users move values from `env` into the store themselves. The README shows `pass show x | brindle secret set x` and the mapping.

## Open Questions

- G-S1, the masked input, waits for the user's answer before it is built.
