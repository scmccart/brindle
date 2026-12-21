# Design

## Context

`env-secrets` (PR #310) and `secrets-unlock-on-request` (PR #312) built the secret store, the instance-wide lock (`src/secrets/lock.rs`, `LockState::{Locked, Unlocking, Unlocked, Unavailable, …}` with `Held`), the start plan (`src/secrets/plan.rs`: `merge`, `resolve`, `without`), and the start path (`src/terminal/start_secrets.rs`). A start that wants a secret asks `Secrets::resolve` on the UI thread, and the session's thread waits for the answer before it spawns (`OnThread::fill`). While locked, `resolve` answers at once with `without(…, Locked)`, so the program starts and its terminal shows the unset line.

The asynchronous path is already there. This change makes the answer wait instead of going without. It also replaces the global `[secrets]` table, swaps three one-line fields for row lists, and moves the section's Unlock into its alert. See proposal.md for why.

## Goals / Non-Goals

**Goals:**
- No program that needs a secret starts while secrets are locked and a Brindle secret is known to be held.
- Every prompt still follows a person's action (`secrets` "Unlock only when the user asks").
- Settings never asks the person to write shell words for variables.

**Non-Goals:**
- No change to the store adapters (Secret Service, Windows Hello), to the lock's transitions, or to `brindle secret`.
- No "start without secrets" escape on the overlay (the user chose Unlock only, 2026-12-21).
- The `args` field stays one line of shell words.
- No migration of an old `[secrets]` table: it is refused, and the person moves it (unreleased config isn't binding).

## Decisions

### 1. The gate is a pure decision

`plan.rs` gains `gate(state: &LockState, wants_secrets: bool, flag) -> Gate` (as built it also takes the saved flag, and `held_back(resolved, flag)` decides after a read whether the start waits):

```rust
pub enum Gate {
    /// Read the store now (unlocked, or nothing wanted).
    Read,
    /// Hold the start until the store can give its secrets.
    Wait(WaitReason),
    /// Go without, saying why (no store on this platform, or nothing held).
    Without(UnsetReason),
}
pub enum WaitReason { Locked, Unlocking, Unavailable(Unavailable) }
```

`Wait` comes only when `held` is `Held::Secrets`, or for an `Unavailable` reason that can pass while the saved flag or the config says a secret is held. `Without` covers `Unavailable::Unsupported` and `Held::Empty`. A mapping to a missing secret is `Read`, and `resolve` reports it missing, as now. The function takes the state as a value (`fcis R1`), and unit tests cover each `LockState` × `Held` pair. A closed enum rules out a start that both waits and goes without (`types R1`), and it has no `_ =>` arm (`railway R3`).

Alternative considered: keep `resolve` answering `without` and restart the program after an unlock. Rejected: the program would run once without its key, which is what the user objected to.

### 2. Waiting starts are held by the `Secrets` entity

`Secrets` keeps `waiting: Vec<Waiting>`, each holding the start's wanted list and its `oneshot::Sender<Resolved>`. `Secrets::resolve` consults `gate`:
- `Read` reads as now;
- `Wait` pushes a `Waiting` and emits `SecretsEvent::Waiting`;
- `Without` answers at once.

When the lock becomes `Unlocked`, the entity reads the store once per distinct secret on the background executor (`process R13`) and answers every `Waiting` whose receiver is still alive. A closed zone has dropped its receiver, so its sender's `send` fails and nothing starts. A dismissed or failed unlock leaves `waiting` untouched. A workstation lock while starts wait changes nothing.

The session's thread already blocks on the answer (`OnThread::fill`), so a waiting start keeps that thread parked. That is one parked thread per waiting zone, and none is started for an agent that shares a running process. Accepted: waiting zones are few. Dropping the zone drops the receiver, which ends the thread (`process R16`: closing it needs no quit work).

### 3. The waiting zone shows its state from the model

The terminal and the agent zone each hold the waiting start's `StartId`, and read what it waits for (`WaitingFor { vars, reason }`) from the `Secrets` entity, so it lives in one place; the id is cleared when the answer arrives. (Planned as a `StartState::WaitingForSecrets` enum on each zone; review accepted the single-owner form.) They observe `Secrets` so the reason follows the lock (locked → unlocking → locked again after a dismissal). The view renders the overlay from that state alone, with no IO in `render` (`process R14`). The overlay's text comes from a pure `notices::waiting_text(vars, reason)`. Its action is a pure function of `reason`: `Locked` → Unlock (`Secrets::ask_unlock`), a passing `Unavailable` → Check again (`Secrets::ask_recheck`), `Unlocking` → none.

A zone that waits is recorded for restore as its profile and directory with no session, so a quit while it waits restores it waiting again. A split of a waiting zone makes its own start, which waits too.

The tab's status stays as it is: the window's locked warning already says secrets are locked. (Considered: a "needs attention" dot on waiting tabs. Left out to keep the change to what the user asked for.)

### 4. The limit reader skips

`quota.rs` asks `gate` before it starts the reader. On `Wait` it records nothing and starts nothing. The next trigger after an unlock (the zone coming into view, or the refresh timer) reads as usual.

### 5. `global_secrets` replaces `[secrets]`

`Config` gains `global_secrets: Vec<GlobalSecret>`. `GlobalSecret` is parsed at the boundary from a string that is both a `SecretName` and an `EnvVar`, so the start plan can't meet a global secret whose name isn't a variable (`types R5`). `merge` takes the global list as `(EnvVar, SecretName)` pairs built from it, so precedence is unchanged.

A top-level `[secrets]` table is a `ConfigFinding::Removed` on the config line (the rest loads), and its entries are ignored. This is a breaking config change, marked `!`.

### 6. Row lists are a GPUI-free model plus a compose-only view

`src/settings_dialog/var_rows.rs` (pure) holds `VarRows { kind: RowKind::{Env, Secret}, rows: Vec<VarRow> }` with `validate(&self, env_vars: &[EnvVar]) -> Vec<RowCheck>`, `to_table()` and `from_table()`, all with unit tests: duplicate, bad name, bad secret name, clash with Environment, and empty rows dropped. Rows open sorted by variable (the config's tables are sorted maps; the user chose sorted over file order, 2026-12-21).

`src/settings_dialog/var_list.rs` renders it by composing `brindle-ui` only, and joins `agent_views_compose_only` (`design R5`). The profile and remote editors embed it. `profiles.rs` stays on `design R5`'s exception list, since the rest of that file is unchanged. Saving writes the tables with `config_edit`, keeping comments as now.

### 7. The Global switch writes at once

A switch is a setting, not a draft (shadcn's Switch is immediate), so turning one writes `global_secrets` through `config_edit` right away and keeps the file's comments. The section's own Save, which only saved "Global mappings", goes with that field.

### 8. Unlock moves into the alert

The section's "Secrets are locked" alert takes `AlertAction` Unlock, as `render_secrets_warning` does for the window. The unavailable alert takes Check again. `Btn::Unlock` leaves the bottom row, and its enable rule moves to the alert's action.

### Design system

| Part | Follows (pinned reference) | Differences |
|---|---|---|
| Waiting overlay | `Empty` with media (lock icon), title, description and content holding one `Button`, https://ui.shadcn.com/docs/components/empty | none |
| Locked alert with Unlock, unavailable alert with Check again | `Alert` with an action, https://ui.shadcn.com/docs/components/alert, as the window warning | none |
| Global switch on a secret row | `Switch` in the `Item`'s actions, https://ui.shadcn.com/docs/components/switch and https://ui.shadcn.com/docs/components/item | none |
| Secret field in a Secrets row | `Combobox` over the store's secrets (while unlisted, the config's names), choosing only a listed name, https://ui.shadcn.com/docs/components/combobox | none (the user chose known names only, 2026-12-21, over a typed-name addition) |
| Variable list (rows of variable and value) | composed from `Field`, `Input`, `Button` (ghost, icon `X` for Remove; outline `sm` with `Plus` for Add), https://ui.shadcn.com/docs/components/field | **approved gap (G-SE1, approved by the user 2026-12-21):** shadcn has no repeatable key/value list. Proposed: a `FieldGroup` of rows. Each row is two `Input`s side by side (variable a third wide, value or secret the rest), then a ghost icon Remove. Add sits under the last row. An invalid row shows its `FieldError` beneath it. With no rows, a `FieldDescription` reads "No variables". Recorded in `ui/README.md`'s gap list when built. |

## Risks / Trade-offs

- **[A global secret makes every start wait while locked]** After each workstation lock on Windows, every new tab shows the overlay until Unlock. → Intended (the user asked for the block). The Global switch is per secret, so it is opt-in.
- **[Parked session threads]** One per waiting zone. → Few zones wait; closing a zone ends its thread.
- **[A waiting agent zone for a shared agent process]** Zones of one profile and host share an agent process. → The shared process's start is what waits; every zone attached to it shows the overlay, and one answer starts the process once.
- **[Restore at login shows several overlays]** → One Unlock starts them all.
- **[An old `[secrets]` table silently loses its mappings]** → The config line names the table and `global_secrets`, and the README says how to move it.

## Migration Plan

None in code. A config with a top-level `[secrets]` table reports a config error until the person lists the secrets in `global_secrets` (renaming the secrets after their variables) or moves the mappings into profiles or remotes. The README's secrets section shows both.

## Open Questions

None.
