# Design

## Context

See `proposal.md` for why. Today (research of the feedback batch, section A, at `0fb8590e`):

- **The target.** `config::RemoteTarget` (`src/config.rs`) is a serde enum tagged by `type` (`ssh`, `container`), `deny_unknown_fields`, holding the identity keys (SSH: `host`, `user`, `port`, `identity_file`, `ssh_args`; container: `engine`, `container`, `user`) and two that aren't identity: `connect_at_launch` and `attachments_dir`. `RemoteTarget::endpoint()` clears those two. It sits on `Profile.remote: Option<RemoteTarget>`.
- **The endpoint.** `server::Host::{Local, Remote(RemoteTarget)}` (`src/server/host.rs`); `Host::of(profile)` is `Remote(target.endpoint())`, and `PartialEq`/`Hash` go through `identity()`, which names every field. Every consumer keys on `Host`: the connections (`server/client.rs`, `CONNECTIONS`), the client token (`host_token`, per process), eager connections (`reattach::eager_hosts`), restore (`session.rs`: `TabState.remote`, `ZoneNodeState.remote` as `RecordedRemote`, compared with `Host::of(profile)`), reattach (`reattach::session_profile`), the sessions palette (`picker/sessions.rs`), recent directories (`recent-dirs.toml`, one list per `Host`), agent option memory (`agent_options.rs`), and the Usage section (`settings_dialog/usage_model.rs`). The recorded target in the state files is the structural `endpoint()` serialized as TOML.
- **Findings.** `ConfigFinding` (`src/config.rs`) lists what Brindle used in place of what the file says (`UnknownTheme`, `Removed`, `AgentOnly`, …); the window's config line shows each until the file is fixed (`railway R10`). The file has no version and is never rewritten on load (`process R15`).
- **The keyed-table precedent.** `[themes.<name>]` is `Config.themes: BTreeMap<String, Theme>`; `ConfigEdit::SaveTheme { original, name, theme }` (`src/config_edit.rs`) renames the table and every reference to it, and `ConfigEdit::DeleteTheme` is refused by `ThemesState` while referenced.
- **The dialog.** `settings_dialog.rs`'s `Section { Profiles, Theme, Fonts, Clipboard, Usage }`; the pure `ThemesState` (`settings_dialog/themes.rs`) holds a list and an editor and returns `ConfigEdit`s; `settings_dialog/profiles.rs` edits the remote inline (`Field::{Remote, SshHost, …, AttachmentsDir}`, validated in `result()`), written by `config_edit::write_profile` as one inline table. `profiles.rs` and `settings_dialog.rs` predate `design R5` (exceptions table); `usage.rs` composes only and is held by `agent_views_compose_only`.

## Goals / Non-Goals

**Goals:**

- A remote defined once and named by any number of profiles, with every remote-scoped key on it.
- No migration of any state file, connection or token: the endpoint stays what it is.
- Old config files keep working unchanged, and the user is told how to move.
- A Remotes section that composes `brindle-ui` only (`design R5`) and follows the pinned reference.

**Non-Goals:**

- A remote's default directory (`remotes-default-directory`) and asking for a directory (`profiles-ask-directory`): this change only leaves room for them.
- Showing a remote's name in place of `user@host` in the sessions palette, the Usage section or the agent breadcrumb (Open Questions).
- Rewriting the user's file on load, or converting inline tables automatically (D5.2).
- Remotes on Windows hosts: a remote endpoint is Linux, as today.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `Remote` (a named remote's table), `RemoteRef::{Named(String), Inline(RemoteTarget)}`, `Config.remotes`, `resolve_remote` and the new `ConfigFinding`s | pure (config parsing, `fcis R1`, `types R6`) | `brindle`, `src/config.rs` |
| `ProfileRemote::{Local, Remote(…), Unknown(String)}`, `Host::of` from it | pure | `src/config.rs`, `src/server/host.rs` |
| `eager_hosts` over every remote | pure | `src/reattach.rs` |
| `ConfigEdit::{SaveRemote, DeleteRemote, MoveRemote}` and the profile write of a name | pure edit planning over `toml_edit` text | `src/config_edit.rs` |
| `RemotesState` (list, editor, validation, rename, delete refusal) | GPUI-free model | `src/settings_dialog/remotes.rs` (new, added to `PURE_MODULES`) |
| The Remotes section's view | shell (entity), composes only | `src/settings_dialog/remotes_view.rs` (new, joins `agent_views_compose_only`) |
| The profile editor's Remote choice and Move to Remotes | model + view (pre-rule file) | `src/settings_dialog/profiles.rs` |
| The refused launch shown in the tab | shell | `src/workspace/launch.rs` (decision), the tab's notice line (shell) |

No crate reference changes. Both new modules sit under `settings_dialog` (Band 3); `config` stays Band 7 (`ports R15`).

## Decisions

### 1. `[remotes.<name>]` tables (D5.1; `types R1`, `R6`)

```toml
[remotes.A8]
type = "ssh"
host = "A8"
user = "ubuntu"
connect_at_launch = true
attachments_dir = "/data/brindle"

[[profiles]]
name = "A8 shell"
remote = "A8"
```

`Config.remotes: BTreeMap<String, Remote>`, where `Remote` is today's `RemoteTarget` with its two non-identity keys (and, after `remotes-default-directory`, `cwd`). TOML makes names unique. A name is any non-empty TOML key; the dialog limits new names to letters, digits, `-`, `_` and `.` so they need no quoting (decision 7). Keyed tables follow `[themes.<name>]`, whose rename and in-use rules the dialog already has; `[[remotes]]` with a `name` field (the alternative) would need `ProfileKey`-style nth handling and lets two entries share a name.

### 2. A profile's `remote` is a name or an inline table (D5.2; `types R6`, `process R15`)

```rust
pub enum RemoteRef {
    Named(String),
    /// Today's form, still read.
    Inline(RemoteTarget),
}
```

`Profile.remote: Option<RemoteRef>` with a hand-written `Deserialize` (a string or a table), so a typo inside an inline table still gets serde's "unknown field `hots`" text rather than an untagged enum's "did not match any variant". An inline table is never converted on load and never written back; it gives `ConfigFinding::InlineRemote { profile }` ("profile `Work`: its remote is an inline table; move it to `[remotes]` (Settings › Profiles › Move to Remotes)"). The alternatives were to keep inline tables with no finding (nothing tells the user remotes moved) or drop them (**breaking** every remote profile); the user said configs "move", so the finding nudges without breaking a file.

### 3. Resolving once, at the boundary (`types R6`, `railway R1`, `R10`)

```rust
pub enum ProfileRemote<'a> {
    Local,
    Remote(&'a RemoteTarget),
    /// `remote = "gone"`: the profile can't be launched.
    Unknown(&'a str),
}
impl Config { pub fn profile_remote(&self, profile: &Profile) -> ProfileRemote<'_>; }
```

`Config::parse` checks every `Named` reference and adds `ConfigFinding::UnknownRemote { name, profile }` for one that isn't defined. A missing reference is not a parse error: the whole file falling back to defaults (`configuration`, "Invalid config falls back to defaults") would punish every other profile for one name. Every consumer that read `profile.remote` calls `profile_remote` instead; `Host::of` becomes `Host::of(config, profile) -> Result<Host, UnknownRemote>`, the one place the name becomes an endpoint. `Unknown` can't be a `Host`, so no connection, restore or recent list can be keyed by a missing name (`types R1`).

A launch of a profile whose remote is `Unknown` is refused where the tab would run: `launch` returns `Launch::Refused(Refusal::UnknownRemote(name))`, and the tab opens showing "remote `gone` isn't defined in the config" on its notice line, with no session started (`railway R6`). It never falls back to local: running a remote profile's command on this machine could do the wrong thing in the wrong place. A restore of a zone whose profile now names an unknown remote attaches its recorded session on its recorded endpoint as today ("Restored zones get their sessions back" keys on the recorded host); a zone with no session record gets the same refusal.

### 4. The endpoint stays structural (D5.3; `types R4`)

`Host::Remote(RemoteTarget)` and `identity()` don't change; the target is the resolved remote's `endpoint()`. So:

- **`session.toml`:** `TabState.remote` and `ZoneNodeState.remote` keep recording the structural target. A tab restored under a profile that now says `remote = "A8"` where it had the same inline table compares equal and keeps its directories. No new field, no migration.
- **`recent-dirs.toml`:** one list per `Host` identity, as today; two names for one host share it.
- **The agent options file:** each session's entry records `RecordedRemote` as today; an option remembered under an inline table is found under the named remote with the same target.
- **Client tokens:** `host_token` hashes the identity per process; unchanged.
- **Connections:** keyed by `Host`; `A8` and `A8-admin` with the same host and user are one connection (today's rule for two profiles).

The name is display and reference only. Renaming a remote changes nothing for open tabs or the state files. The alternative, the name as identity, would break restore and recent directories on every rename and give one host two connections.

### 5. Connecting at launch (D5.4, D5.5)

`eager_hosts(config)` returns the endpoint of every remote with `connect_at_launch = true`, named or inline, referenced by a profile or not, deduplicated by `Host`. An unreferenced remote connecting is its own setting, not a profile's; the alternative (only referenced remotes) would leave a remote's switch doing nothing with no sign why.

`attachments_dir` is read from the resolved remote (`agent/spawn.rs`), named or inline. On a terminal profile it changes nothing, as today.

### 6. Config edits (`process R15`; `configuration` "Writes from Brindle preserve the file")

In `config_edit.rs`, mirroring the themes:

- `SaveRemote { original: Option<String>, name: String, remote: Remote }` writes `[remotes.<name>]` with blank optional keys absent and `connect_at_launch` only when on. With `original = Some(old)` and `old != name` it renames the table in place (its comments kept) and rewrites every profile's `remote = "old"` to `remote = "name"`, in the same write.
- `DeleteRemote { name }` removes the table. The edit is planned only when no profile names it; `RemotesState` refuses first (decision 8), and the edit re-checks the file's text it is applied to, returning `EditError::InUse(profiles)` if the file changed underneath.
- `MoveRemote { at: ProfileRef, name: String }` writes the profile's inline table as `[remotes.<name>]` (its keys as they were) and replaces the profile's `remote` with `"name"`, in one write. Refused when `name` is taken, unless that remote's target, `connect_at_launch` and `attachments_dir` equal the inline table's, in which case only the profile's `remote` changes (moving the second of two identical inline tables reuses the first's remote).
- `write_profile` writes `remote = "name"` for a named remote and leaves an inline table as it is unless the editor changed the choice.

Each edit is a pure function from the file's text to new text, unit-tested with comments around the tables; the write goes through a temporary file and a rename as every config write does.

### 7. The Remotes section (`fcis R1`, `R5`; `design R5`)

`Section::Remotes` comes after `Profiles` (D5.1's "config screen"): "Profiles", "Remotes", "Theme", "Fonts", "Clipboard", "Usage".

`RemotesState` (pure, `src/settings_dialog/remotes.rs`) reads the remotes from the file's text it is given, as `ThemesState` does, so the section works when another part of the file has an error. It holds:

- the list: each remote's name, its kind and target text (`ssh:A8`, `container:devbox`), and how many profiles name it (`used by 2 profiles`, none when 0), in name order;
- the editor: Name, Type (`ssh`, `container`), the kind's fields (as today's profile block: host, user, port, identity file, SSH arguments; engine, container, user), Connect at launch, Attachments directory; validation as "Remote target validation" today plus the name rule (non-empty, letters, digits, `-`, `_`, `.`, not another remote's name);
- `ListMode` and the same keys as the Profiles and Theme lists: `n` new, `e`/enter edit, `d` delete with an inline confirmation, `Save`/`Discard`.

```rust
pub enum DeleteCheck { Delete, InUse(Vec<String>) } // the profiles naming it, in config order
```

The view (`remotes_view.rs`) composes `brindle-ui` only and joins `agent_views_compose_only`'s list. The dump gains `--- settings section=Remotes mode=… selected=… field=… invalid=[…] can_save=… error=…`, and `settings-row:NAME` names a remote's row.

### 8. Deleting a remote in use is refused (D5.4)

`d` on a remote that a profile names shows, in place of the confirmation, an `Alert` saying the remote is in use and listing the profiles (`A8 is used by A8 shell and Claude on A8`); nothing is removed. The alternative, delete and make those profiles local, would silently move their commands to this machine.

### 9. The profile editor (`settings-dialog` "Remote target in the profile editor")

The remote block becomes one **Remote** `Select`: `none`, each named remote by name, and, when the opened profile has an inline table, `inline (ssh:A8)`. Choosing `inline` shows today's inline fields (so a user who keeps inline tables can still edit them); choosing a name shows the remote's target text as a `FieldDescription` and an **Edit remote** button that opens it in the Remotes section (leaving the profile editor only when it has no unsaved edits, as "Dialog sections" says). With `inline` chosen, a **Move to Remotes** button asks for a name (pre-filled from the host or container, made unique with `-2`, …) and plans `MoveRemote`; after it the Remote choice shows the new name. The `Attachments` field moves to the remote editor; on `inline` it stays in the profile editor as today.

`profiles.rs` is a pre-rule file (`design R5` exceptions): the changed block composes `brindle-ui` (`Select`, `Button`, `FieldDescription`) and sets no new styling; the file joins `agent_views_compose_only` only when it is rewritten, not here.

### 10. The profile list shows the remote

A profile row shows its remote's name (`A8`) beside its name, and `inline ssh:A8` for an inline table (today it shows `ssh:A8`). A profile naming an undefined remote shows `A8 (not defined)`.

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The Remotes section's list of remotes: one row per remote, its name, `ssh:A8`, `used by 2 profiles`, the selected row marked, up/down to move | no counterpart: shadcn/ui has no selectable list (listbox) at the pinned reference; the Profiles and Theme lists are pre-rule custom views | **gap to approve, G34.** Proposed: an `ItemGroup` of `Item`s (https://ui.shadcn.com/docs/components/item), size `Sm`, title the name, description the target, a secondary `Badge` (https://ui.shadcn.com/docs/components/badge) for `used by N`, the selected row the `Muted` variant, the group taking the `listbox` role and each item `option` with its selected state through `a11y::Semantic` (a Brindle addition to Item, `design R8`, R9). Alternative: a `Command` list (https://ui.shadcn.com/docs/components/command) with its input hidden, which has listbox semantics but a search model the list doesn't need |
| The remote editor's fields | Field (`Field`, `FieldLabel`, `FieldDescription`, `FieldError`), https://ui.shadcn.com/docs/components/field; Input, https://ui.shadcn.com/docs/components/input; Select, https://ui.shadcn.com/docs/components/select; Switch, https://ui.shadcn.com/docs/components/switch | none |
| Save, Discard, New, Edit, Delete, Edit remote, Move to Remotes | Button (`default`, `outline`, `destructive` for Delete), https://ui.shadcn.com/docs/components/button | none |
| The delete confirmation | Alert, https://ui.shadcn.com/docs/components/alert, with two Buttons, as the profile and theme lists confirm today | constraint: an Alert Dialog (https://ui.shadcn.com/docs/components/alert-dialog) is the reference for a confirmation, but `brindle-ui` has none until `ui-alert-dialog` lands (proposal stage); the section moves to it then |
| "In use" refusal | Alert (`destructive`), https://ui.shadcn.com/docs/components/alert | none |
| The profile editor's Remote choice and the remote's target text | Select and FieldDescription, as above | none |
| The section in the section list | Tabs (vertical), https://ui.shadcn.com/docs/components/tabs, as the dialog's other sections | none |

## Risks / Trade-offs

- [`Profile.remote`'s type changes, touching every consumer listed in Context] → one resolver (`profile_remote`), and `Host::of` returning a `Result`, so the compiler finds each site; nothing else learns of names.
- [A user edits `[remotes.A8]`'s host while tabs run there] → as today for a profile's target ("A tab stays on its host"): open tabs stay, new tabs go to the new host.
- [Hand-written TOML with the same remote inline in many profiles] → the finding names each profile; Move to Remotes on the second reuses the first's remote when identical (decision 6), so moving them all ends with one table.
- [The config line grows one finding per inline profile] → findings are listed as today; the line already handles several. A user who prefers inline tables sees them until they move (Open Questions).
- [A rename races a hand edit of the file] → every edit plans against the text it is applied to (as `SaveTheme` does); a reference that changed underneath is left as the file has it.

## Migration Plan

Nothing migrates. Old files load unchanged with a finding per inline table. A user moves a profile's remote with Move to Remotes, or by hand. Rollback to an older Brindle: a file using `[remotes]` or `remote = "name"` is an unknown key and a wrong type there, so the older build falls back to defaults and shows why (`process R15`), as for any newer key; the user's file is untouched.

## Open Questions

- G34, the remote list (Design system): the proposed Item list with listbox semantics, or a Command list. Behaviour, specs and tasks don't change with the answer.
- Should the sessions palette's endpoint groups, the Usage section's host cards and the agent breadcrumb's host prefix show the remote's name when exactly one named remote has that endpoint? Recommended later, in its own change; it changes no stored state.
- Should a user be able to silence the inline-table finding (for a file shared with an older Brindle)? Recommended no until asked.
