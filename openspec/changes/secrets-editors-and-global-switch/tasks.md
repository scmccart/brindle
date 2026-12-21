# Tasks

## 1. Pure decisions and config parsing

- [x] 1.1 Add `Gate`, `WaitReason` and `gate(state, wants_secrets)` to `src/secrets/plan.rs` (design 1), with a unit test for each `LockState` × `Held` pair, `Unavailable::Unsupported` going without, and a missing secret reading; verify with `cargo test -p brindle secrets::plan`.
- [x] 1.2 Add `notices::waiting_text(vars, reason)` and the overlay's action as a pure function of `WaitReason` in `src/secrets/notices.rs`, with unit tests naming each variable and each reason; verify with `cargo test -p brindle secrets::notices`.
- [x] 1.3 Parse `global_secrets` into `GlobalSecret` (valid secret name and variable name, duplicates counted once), and report a top-level `[secrets]` table as `ConfigFinding::Removed` on the config line, ignoring its entries (design 5). Add unit tests for the scenarios in the `configuration` delta. Verify with `cargo test -p brindle settings`.
- [x] 1.4 Build the start plan's global scope from `global_secrets` in `merge`, keeping precedence (`configuration` "Secret mappings take precedence by scope"), with the existing merge tests moved to it; verify with `cargo test -p brindle secrets::plan`.
- [x] 1.5 Add `src/settings_dialog/var_rows.rs` (design 6: `VarRows`, `RowKind`, `validate`, `from_table`, `to_table`), with unit tests for duplicates, bad names, bad secret names, a clash with Environment, order kept, and empty rows dropped; verify with `cargo test -p brindle settings_dialog::var_rows`.
- [x] 1.6 Add `config_edit` writers for `global_secrets` and for `env`/`secrets` tables from rows, keeping comments, with unit tests on a commented file, an emptied table removed, and a value holding quotes; verify with `cargo test -p brindle config_edit`.

## 2. The lock holds waiting starts

- [x] 2.1 Give `Secrets` its `waiting` list (design 2). `resolve` consults `gate`. An unlock answers every live waiter with one background read per secret. A dismissal or failure leaves them waiting. A dropped receiver starts nothing. Add entity tests in a GPUI test app with the stand-in store: wait while locked, answer on unlock, keep waiting on dismissal, skip a dropped waiter, two waiters answered by one unlock. Verify with `cargo test -p brindle secrets`.
- [x] 2.2 Make the Antigravity limit reader skip on `Gate::Wait` and read at the next trigger after an unlock (design 4), with the decision's unit test in `secrets::plan` and an entity test; verify with `cargo test -p brindle secrets`.

## 3. Waiting zones

- [x] 3.1 Give the terminal's and the agent zone's start paths a waiting state (the start's `StartId`, read from `Secrets`; design 3), set from a waiting ask and cleared by the answer, with the terminal session thread parked as now (design 3). Verify with a Workspace test: a tab opened while locked spawns no program until an unlock.
- [x] 3.2 Render the waiting overlay as a `brindle-ui` `Empty` with an Unlock or Check again `Button` (design system table), in a compose-only module added to `agent_views_compose_only` in `tests/architecture.rs`, with a hit target for `--click`. Verify with view tests in a GPUI test window: locked shows Unlock only, unlocking shows no action, a passing unavailability shows Check again, and no value appears.
- [x] 3.3 Record a waiting zone for restore as its profile and directory with no session, and make a split of a waiting zone wait too; verify with Workspace tests for quit-while-waiting restore and the split.
- [x] 3.4 Cover one unlock starting waiting zones in two windows, and a closed tab starting nothing, with Workspace tests; verify with `cargo test -p brindle workspace`.
- [x] 3.5 Add an e2e case under `tests/e2e/cases/secrets.rs` with the stand-in store locked: a tab waits, `--click @unlock-waiting` in the overlay unlocks the stand-in, and the program then has the variable (dump checked). Verify with `BRINDLE_E2E=1 scripts/with-xvfb cargo test --test e2e secrets`, run in a `systemd-run --user --scope`.

## 4. Secrets section

- [x] 4.1 Put Unlock in the locked alert's `AlertAction` and Check again in the unavailable alert's, and remove `Btn::Unlock` from the bottom row (design 8). Verify with a settings window test: a locked store with `github` held shows Unlock only in the alert.
- [x] 4.2 Add each row's Global `Switch`, which writes `global_secrets` at once (design 7). It is disabled with its reason for a name that isn't a variable, and on for a missing listed name. Remove the "Global mappings" field and the section's Save. Rows say "global" where listed. Verify with settings window tests for the "Global switch per secret" and "Secrets section list" scenarios.
- [x] 4.3 Make Delete's confirmation name a global use, and keep the `global_secrets` entry after a delete; verify with a settings window test for "Delete a mapped secret".

## 5. Variable list editors (G-SE1, approved 2026-12-21)

- [x] 5.1 Add `src/settings_dialog/var_list.rs`, composing `Field`, `Input`, `Combobox` and `Button` as G-SE1 approved, and add it to `agent_views_compose_only`. Verify with view tests: Add focuses the new row's variable, Remove drops the row, an invalid row shows its `FieldError`, and the Combobox offers the store's and the config's names.
- [x] 5.2 Replace the profile editor's Environment and Secrets fields, and the remote editor's Secrets field, with the list. Saving writes through 1.6. Verify with settings window tests for the "Variable list editors", "Variable list validation", "Profile field validation", "Profile editor field list" and "Secret mappings in the editors" scenarios.

## 6. Docs and integration

- [x] 6.1 Update README's secrets section (`global_secrets`, the overlay, moving an old `[secrets]` table) and `docs/code-map.md`'s `secrets`, settings and zone entries; verify that every key the README names parses in a unit test config.
- [x] 6.2 Add manual checks to `docs/manual-checks/README.md`: the overlay's Unlock raising Windows Hello after a workstation lock, a dismissed Hello keeping zones waiting, and a KeePassXC-locked store on Linux. Verify that each entry names its steps and expected result.
- [ ] 6.3 Run `cargo test --workspace` and `cargo clippy --locked --workspace --all-targets -- -D warnings`, and have the brindle-windows session build and test the branch; verify all pass.

## Workflow follow-up

- Archive the change on the implementation PR, syncing its delta specs.
