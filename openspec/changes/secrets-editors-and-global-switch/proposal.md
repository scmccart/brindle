# Proposal

## Why

The user tested env secrets on Windows and found three faults:
- A program that needs a secret starts without it while secrets are locked, which doesn't feel right in use.
- The one-line `VAR=secret-name …` and `KEY=value …` fields are easy to get wrong.
- The Secrets section's "Secrets are locked" alert has no Unlock of its own: the button sits in the row at the bottom.

Global mappings that rename a secret also add nothing over giving the secret under its own name.

## What Changes

- **BREAKING:** a start that needs a secret while secrets are locked no longer goes without it. Its zone waits behind an overlay that names the secrets and offers Unlock, and nothing else. One unlock starts every waiting zone in every window. The overlay's Unlock is a user action, so a restore or a restart still never prompts on its own. A program already running keeps running. A mapping to a secret that isn't in an unlocked store still starts with its "missing" line.
- While secrets are unavailable for a reason that can pass (no Secret Service provider yet, Hello not set up, a store failure) and a Brindle secret is known to be held, zones wait the same way. The overlay names the reason and offers Check again. Where the platform has no store at all, starts go ahead without secrets, as today.
- The Antigravity limit reader skips its read while secrets are locked or unavailable, because it has no zone to show an overlay in.
- **BREAKING:** the top-level `[secrets]` table (global `VAR = "secret-name"` mappings) is replaced by `global_secrets`, a list of secret names. Each listed secret goes to every program under its own name. A config that still has a top-level `[secrets]` table gets a config error saying so. A global secret's name must be a valid variable name.
- Settings → Secrets gives each row a "Global" switch, which writes `global_secrets`, and loses the "Global mappings" field. A row whose name isn't a valid variable name has its switch disabled, with the reason.
- The profile editor's Environment and Secrets fields, and the remote editor's Secrets field, become row lists. Each row holds a variable name and either a value (Environment) or a secret chosen from the known names (Secrets), with a Remove button, and an Add button appends a row. Rows are checked one by one, and the shell-word one-line format goes away.
- The Secrets section's locked alert carries Unlock in its action slot, as the window warning does. The separate Unlock button in the bottom row goes.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `secrets`: starts that need a secret wait while locked or while a passing unavailability lasts; the zone overlay and its Unlock; the limit reader skips; global secrets under their own names.
- `configuration`: `global_secrets` replaces the top-level `[secrets]` table; the precedence order names it.
- `profiles`: a profile's `secrets` table states its own rules instead of pointing at the global table.
- `remote-connections`: a remote's `secrets` table states its own rules instead of pointing at the global table.
- `settings-dialog`: row-list editors for Environment and Secrets; the per-secret Global switch replaces "Global mappings"; Unlock in the locked alert; Environment validation per row.

## Impact

- `src/secrets/` (start resolution, the lock, the notices), `src/terminal/start_secrets.rs`, the zone and terminal start paths in `src/workspace*`, `src/zone_view.rs` and the agent zone, the limit reader in `src/agent/model/quota.rs`.
- `src/settings.rs` (config parsing of `global_secrets`, the refusal of `[secrets]`), `src/config_edit.rs` (writing `global_secrets`, `env` and `secrets` tables from rows).
- `src/settings_dialog/` (`secrets.rs`, `secrets_model.rs`, `profiles.rs`, `remotes.rs`, `remotes_view.rs`) and a new row-list editor composed in `brindle-ui`.
- View and Workspace tests under `src/workspace/window_tests/settings/`; e2e cases for the waiting zone; the manual checks list for the Windows Hello path.
- README's secrets section and `docs/code-map.md`.
