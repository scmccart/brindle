# Proposal

**Depends on:** `settings-in-a-tab` (the Secrets section and the mapping fields are built in the settings tab, not in the overlay).
**Next:** nothing depends on it.

## Why

API keys and tokens that programs read from the environment have two homes today, and both are easy to find. One is a profile's `env` table, plaintext in the config file, where dotfile repos, backups and a `grep` across home all see it. The other is a user-level variable, where every program sees it. Brindle should keep such values in the operating system's secret store and put them only into the environment of the programs that need them.

## What Changes

- **Secrets live in the OS store.**
  - On Linux that is the freedesktop Secret Service, through whichever provider owns the bus name (gnome-keyring, KWallet, KeePassXC).
  - On Windows, values are encrypted with a key derived from a Windows Hello key credential's signature, and the ciphertext is kept in Credential Manager, so the PIN or biometric is needed to read them.
  - The config holds names only.
- **Secrets are write-only in Brindle.** Brindle can set, replace and delete a secret, and list its name and where it is mapped. Brindle never shows a value. Once a program has the variable, the program can print it: that is the point.
- **A new `secrets` table maps environment variables to secret names in three scopes:** a top-level `[secrets]` table, `secrets` in a `[remotes.<name>]` table, and `secrets` in a profile.
  - The most specific scope wins: global, then remote, then profile. Within one scope a secret wins over the scope's plain `env`.
  - The same variable in both `env` and `secrets` of one scope is a config error.
  - Plain values still go in `env`. **BREAKING:** none for existing configs. `secrets` is a new key in each place.
- **Secrets are resolved by Brindle at each start.** That covers a terminal, an agent, a split, a restart and Continue conversation. The values go into the environment the request already carries. Remotes need no store: their server only sees resolved values.
- **One global lock.**
  - While the store is locked, starts that need a secret wait, and one unlock prompt serves all of them: the provider's own dialog on Linux, Windows Hello on Windows.
  - An unlock lasts for the Brindle run and ends when the workstation locks.
  - When the prompt is dismissed or fails, or there is no store, everything waiting starts without its secrets. Each program says so in its terminal or zone, and one window warning carries an Unlock action. While locked, the command palette offers "Unlock Secrets".
  - Programs already running keep the environment they started with.
- **A Secrets section in settings** lists each secret's name and where it is mapped, with Set, Replace and Delete. The value field is masked, and nothing shows it again. The section is disabled, with the reason, when there is no store. The profile and remote editors each get a Secrets field beside Environment.
- **`brindle secret set NAME`, `brindle secret rm NAME` and `brindle secret list`** manage the store from a shell. `set` reads the value from standard input only, so it never reaches shell history.
- **Environment values are redacted in debug output.** The request types that carry an environment print variable names only.

## Capabilities

### New Capabilities
- `secrets`: the secret store on each platform, the lock and unlock, write-only management (settings and CLI), resolution at start, and the warnings when a secret is missing or locked.

### Modified Capabilities
- `configuration`: the `[secrets]` table and its config errors.
- `profiles`: a profile's `secrets` table and its precedence over the global and remote scopes.
- `remote-connections`: a remote's `secrets` table, and that resolved secrets reach remote programs as environment.
- `settings-dialog`: the Secrets section, and the Secrets field in the profile and remote editors.
- `command-line`: the `secret` subcommand.
- `command-palette`: "Unlock Secrets" while the store is locked.

## Impact

- **New:** `src/secrets/` holds the pure resolution and lock model, the shell entity and the platform seam (`linux.rs` on `oo7`, `windows.rs` on Credential Manager, Hello and CNG).
- **Config and environment:** `src/config.rs` and `src/config_edit.rs` (the tables), and `src/session_env/` (merging resolved secrets).
- **Starting programs:** the start paths for terminals and agents, local and remote, which now wait on the lock.
- **Settings and commands:** `src/settings_dialog/` (Secrets section, editor fields), `src/actions.rs` and the palette (Unlock Secrets), and the CLI parser in `src/main.rs`.
- **Protocol:** `remote-protocol/src/client.rs` gets a redacting `Debug` for environments, with the wire format unchanged.
- **Dependencies:**
  - Linux: `oo7` (already in the lockfile through `gpui_platform`).
  - Windows: new `windows` crate features (`Security_Credentials`, `Win32_Security_Credentials`, `Win32_Security_Cryptography`, `Win32_System_RemoteDesktop`).
  - `docs/architecture/README.md`'s `ports R4` row gets the new seam.
- **Docs:** README (configuration and secrets) and `docs/code-map.md`.
