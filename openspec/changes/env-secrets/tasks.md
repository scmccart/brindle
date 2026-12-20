# Tasks

Prerequisite: `settings-in-a-tab` has landed (group 6 builds in the settings tab).

## 1. Shared contracts

- [x] 1.1 `remote-protocol/src/client.rs`: redacting `Debug` for every message carrying `env` (`SPAWN`'s request, `SpawnAgent`, `AgentRestart`, the relay request), keys only, with an unchanged wire format. Verify with a unit test that `{:?}` of each holds no value, and a transcript test that the serialized bytes equal the current ones
- [x] 1.2 Seam item sets, with an item for every platform (`ports R4`, `R8`). Add both seams to the `SEAMS` list in `tests/architecture.rs` and the seams table in `docs/architecture/ports-and-adapters.md`. Verify `cargo test -p brindle --test architecture` passes:
  - `src/secrets/store.rs` with `store/{linux,windows,other}.rs`: `available`, `unlock`, `list`, `get`, `set` and `delete`, returning `StoreError`, a closed enum in Brindle's terms;
  - `src/secrets/session_lock.rs` with `{linux,windows,other}.rs`: workstation-lock events.

## 2. Pure core (unit tests in the same files)

- [x] 2.1 `src/secrets/names.rs`: `EnvVar` and `SecretName` parsing (1–64 chars of `[A-Za-z0-9._-]`; a var that isn't empty and holds no `=` or NUL). Verify with unit tests for accept and refuse
- [x] 2.2 `src/secrets/plan.rs`: scope merge (global → remote → profile, plain `env` included) into `StartEnv { plain, wanted }`, and `resolve(wanted, looked_up) -> Resolved { env, unset }`. Verify with unit tests for each precedence scenario in the `configuration` and `remote-connections` deltas
- [x] 2.3 `src/secrets/lock.rs`: `LockState`, `LockEvent` and `Effect` with transitions for every state × event, and no `_ =>`. Verify with unit tests:
  - one prompt for many starts;
  - a dismissal releases everything waiting without secrets and warns;
  - a workstation lock relocks;
  - a start while unavailable;
  - unlock from the warning.
- [x] 2.4 `src/secrets/notices.rs`: the texts of the waiting line, the unset line (locked, unavailable or missing, naming var and secret, never the value) and the window warning. Verify with unit tests
- [x] 2.5 `SecretValue(Zeroizing<String>)` with a redacting `Debug` and no `Display`. Verify with a unit test

## 3. Config

- [x] 3.1 `src/config.rs`: the top-level `[secrets]`, `Remote.secrets` and `Profile.secrets`, parsed into the `names.rs` types, with config errors for invalid names and values and for a var in both `env` and `secrets` of one scope. Verify with config unit tests for each scenario in the `configuration` delta
- [x] 3.2 `src/config_edit.rs`: write a scope's `secrets` table, keeping comments. Verify with unit tests for profile, remote and global
- [x] 3.3 `session_env`: build each start's environment from `StartEnv` plus the resolved values in place of `child_env(profile)` alone. Verify with a unit test

## 4. Platform seams

- [x] 4.1 Linux store on `oo7` (gpui's 0.7.3 and its features, `Keyring::host()` only):
  - items labelled `Brindle secret <name>` with attributes `application=brindle` and `brindle-secret=<name>`;
  - no Secret Service maps to `Unavailable(NoSecretService)`;
  - a dismissed prompt maps to `Dismissed`.
  Add `oo7` with `cargo update -p oo7` only. Verify with a real-process test against a private `dbus-daemon` running `gnome-keyring-daemon` when it's installed (skipped otherwise), and with a unit test on the error mapping
- [x] 4.2 Windows store: Hello `KeyCredentialManager` (create, open, sign the fixed challenge) with a determinism self-check, SHA-256 → AES-256-GCM through CNG, and a versioned blob in `CredWriteW` under `brindle-secret:<name>`; `CredEnumerateW` to list. Add the `windows` 0.61 features. Verify with unit tests of the blob encode and decode on fixed keys. Hand the Hello round trip to the brindle-windows session to run
- [x] 4.3 `other.rs` store: `Unavailable(Unsupported)`. Verify that it builds
- [x] 4.4 Linux session lock through logind's `Session.Lock` and `LockedHint` over the existing `zbus` 5. Windows session lock through `WTSRegisterSessionNotification` on a message-only window. Verify the Linux side with a real-process test on a private bus that emits `Lock`, and send the Windows side to the brindle-windows session
- [x] 4.5 The `BRINDLE_TEST_SECRET_STORE` stand-in (a JSON fixture with availability, lock, next-prompt outcome and values, writing in memory only) in builds that honour `BRINDLE_TEST_*`, listed by `--list-fault-switches`, plus the `SimulateWorkstationLock` debug action. Verify with a unit test that a release-shaped build ignores it

## 5. Shell

- [x] 5.1 `src/secrets/mod.rs`: the `Secrets` GPUI global that owns `LockState`, runs store calls on the background executor (`process R13`), and applies effects (prompt, release, warn). Verify with entity tests through the stand-in seam
- [x] 5.2 Start paths: the terminal start (`terminal/mod.rs`), the relay request (`server/client/relay.rs`), agent spawn and agent restart or Continue resolve through `Secrets` when `wanted` isn't empty. Each shows the waiting line meanwhile, sends once resolved, and shows the unset lines. A closed waiting tab drops its start. Verify with Workspace tests in a GPUI test window:
  - a restore with three waiting tabs gets one prompt;
  - a dismissal starts them without secrets and shows the lines;
  - a tab without secrets starts at once;
  - Continue conversation resolves again.
- [x] 5.3 Window warning (`Alert` with an Unlock action, through the window notices) and "Unlock Secrets" in the command palette while locked (a `Command` item). Verify with Workspace tests for each state, including that the command isn't offered while unlocked, unavailable or prompting
- [x] 5.4 `brindle secret set|rm|list` in the CLI parser, before the instance hand-off, with no window:
  - stdin only, refusing a TTY, an empty stdin or an extra argument (status 2);
  - store failures exit 1.
  Verify with CLI parse unit tests, and a real-process test through the stand-in for set, list and rm

## 6. UI (in the settings tab)

- [ ] 6.1 G-S1: a masked mode on brindle-ui's text input, matching shadcn `Input type="password"` (`•` per grapheme, no reveal, copy and cut refused, paste and IME kept). Record it in `ui/README.md`. Verify with brindle-ui unit tests for painting, copy refusal, paste and IME commit
- [ ] 6.2 `src/settings_dialog/secrets.rs`, the Secrets section:
  - `Item` rows with name and mappings, and a `Badge::destructive` "missing";
  - Set and Replace in a `Dialog` with `Field` rows and the masked input;
  - Delete through an `AlertDialog` naming the mappings;
  - the "Global mappings" field;
  - the disabled state with its reason, and the locked state with Unlock;
  - its `--- settings section=Secrets …` dump line.
  Verify with view tests in a GPUI test window through the stand-in, one per scenario in the `settings-dialog` delta
- [ ] 6.3 The Secrets field in the profile and remote editors (`VAR=secret-name …`), with validation and the clash with Environment blocking Save. Verify with view tests for map, clash and save
- [ ] 6.4 Add "Secrets" to the section list after "Remotes". Verify with an update to the section-order view test

## 7. End-to-end and docs

- [ ] 7.1 e2e case `secrets_locked_restore`, through `BRINDLE_TEST_SECRET_STORE`: a mapped profile starts after the stand-in's unlock with the variable set (`--wait-for` on `env` output), and a dismissed prompt shows the unset line and the window warning. Verify with `BRINDLE_E2E=1 cargo test --test e2e secrets_locked_restore` under `scripts/with-xvfb`
- [ ] 7.2 Manual checks in `docs/manual-checks/README.md`:
  - a real gnome-keyring unlock prompt and a KWallet or KeePassXC provider;
  - Windows Hello on set and on unlock;
  - the workstation lock relocking.
  Verify that the entries exist with steps
- [ ] 7.3 `README.md` (a Secrets section: tables, precedence, `brindle secret`, the threat model) and `docs/code-map.md` (`secrets/`). Run `cargo clippy --locked --workspace --all-targets -- -D warnings` and `cargo test --workspace`, both passing
