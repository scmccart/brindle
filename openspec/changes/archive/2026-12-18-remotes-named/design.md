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
- A remote's name is its identity (the user's decision of 2026-12-18, replacing D5.3): everything that records or keys a remote uses the name, a rename shows a warning in the dialog, and no state file is migrated (what an earlier build recorded is read as unrecorded, lost once, accepted).
- A profile's `remote` is only a name (the user's decision of 2026-12-18, replacing D5.2). An old file's inline table is named on the config line with how to move it, and its profile refuses to launch rather than running locally.
- A Remotes section that composes `brindle-ui` only (`design R5`) and follows the pinned reference.

**Non-Goals:**

- A remote's default directory (`remotes-default-directory`) and asking for a directory (`profiles-ask-directory`): this change only leaves room for them.
- Showing a remote's name in place of `user@host` in the sessions palette, the Usage section or the agent breadcrumb (Open Questions).
- Reading inline tables, converting them, rewriting the user's file on load, or a "Move to Remotes" action (decision 2): the user edits the file by hand.
- Remotes on Windows hosts: a remote endpoint is Linux, as today.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `Remote` (a named remote's table), `RemoteRef::{Named(String), Table}`, `Config.remotes`, `profile_remote` and the new `ConfigFinding`s | pure (config parsing, `fcis R1`, `types R6`) | `brindle`, `src/config.rs` |
| `ProfileRemote::{Local, Remote(…), Unusable(RemoteProblem)}`, `RemoteName`, `Host::Remote { name, target }` with the name as identity, `Host::of` and `Host::recorded` from them | pure | `src/config.rs`, `src/server/host.rs` |
| `RecordedRemote::{Named(RemoteName), Unread}` in `session.toml`, `recent-dirs.toml` and the agent options file | pure (state-file decoding, `process R15`) | `src/session.rs` |
| The connection registry keyed by name and target | shell | `src/server/client.rs` |
| `eager_hosts` over every named remote | pure | `src/reattach.rs` |
| `ConfigEdit::{SaveRemote, DeleteRemote}` and the profile write of a name | pure edit planning over `toml_edit` text | `src/config_edit.rs` |
| `RemotesState` (list, editor, validation, rename, delete refusal) | GPUI-free model | `src/settings_dialog/remotes.rs` (new, added to `PURE_MODULES`) |
| The Remotes section's view | shell (entity), composes only | `src/settings_dialog/remotes_view.rs` (new, joins `agent_views_compose_only`) |
| The profile editor's Remote choice | model + view (pre-rule file) | `src/settings_dialog/profiles.rs` |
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

`Config.remotes: BTreeMap<RemoteName, Remote>`, where `Remote` is a `RemoteTarget` (now only how to connect: the kind's keys, `#[serde(flatten)]`) beside `connect_at_launch` and `attachments_dir` (and, after `remotes-default-directory`, `cwd`), which leave `RemoteTarget`. The name is the remote's identity (decision 4). TOML makes names unique. A name is any non-empty TOML key; the dialog limits new names to letters, digits, `-`, `_` and `.` so they need no quoting (decision 7). Keyed tables follow `[themes.<name>]`, whose rename and in-use rules the dialog already has; `[[remotes]]` with a `name` field (the alternative) would need `ProfileKey`-style nth handling and lets two entries share a name.

### 2. A profile's `remote` is only a name (the user's decision of 2026-12-18, replacing D5.2; `types R6`, `railway R10`, `process R15`)

D5.2 kept inline tables readable, with a finding and a "Move to Remotes" action. The user replaced it on 2026-12-18: "I'm the only consumer, apply the change by breaking things and I'll fix my config." So an inline table is not read at all: there is no compatibility reader, no migration, no move action and no `RemoteTarget` on a profile. **This is a breaking change**; the implementation PR's title takes `!`.

```rust
pub enum RemoteRef {
    Named(String),
    /// `remote = { … }`: the old inline form, no longer read. Its keys
    /// are not parsed; it only records that the profile can't run.
    Table,
}
```

`Profile.remote: Option<RemoteRef>` with a hand-written `Deserialize`: a string is `Named`; a table is `Table`, its contents skipped (`serde::de::IgnoredAny`), so an old file's table can't fail the whole file over a key the old form allowed; anything else (`remote = 3`) is a type error as today. `Table` holds no target, so nothing can connect with it (`types R1`).

A `Table` gives `ConfigFinding::InlineRemote { profile }`: "profile `Work`: an inline remote table is no longer read; move its keys under `[remotes.<name>]` and set `remote = \"<name>\"`; its tabs won't open until then". It is a variant of its own, not `ConfigFinding::Removed`: `Removed` says the key "is ignored", which reads as "the profile runs without it", that is locally, and its launches are refused instead (decision 3). The rest of the file loads; making the file invalid would punish every other profile for one table (as for an unknown name). The alternatives were D5.2 (read and nudge) and treating the profile as local (silently running its command on the wrong machine).

### 3. Resolving once, at the boundary (`types R6`, `railway R1`, `R10`)

```rust
pub enum ProfileRemote<'a> {
    Local,
    Remote(&'a Remote),
    /// The profile can't be launched.
    Unusable(RemoteProblem<'a>),
}
pub enum RemoteProblem<'a> {
    /// `remote = "gone"`.
    Unknown(&'a str),
    /// `remote = { … }` (decision 2).
    InlineTable,
}
impl Config { pub fn profile_remote(&self, profile: &Profile) -> ProfileRemote<'_>; }
```

`Config::parse` checks every `Named` reference and adds `ConfigFinding::UnknownRemote { name, profile }` for one that isn't defined. A missing reference is not a parse error: the whole file falling back to defaults (`configuration`, "Invalid config falls back to defaults") would punish every other profile for one name. Every consumer that read `profile.remote` calls `profile_remote` instead; `Host::of` becomes `Host::of(config, profile) -> Result<Host, RemoteProblem>`, the one place the name becomes an endpoint. `Unusable` can't be a `Host`, so no connection, restore or recent list can be keyed by a missing name or an unread table (`types R1`). A recorded name becomes a `Host` the same way, through `Host::recorded(config, &RemoteName) -> Result<Host, RemoteProblem>` (`Unknown` when no remote has the name; decision 4).

A launch of a profile whose remote is `Unusable` is refused where the tab would run: `launch` returns `Launch::Refused(Refusal::Remote(problem))`, and the tab opens showing the reason on its notice line ("remote `gone` isn't defined in the config", or "this profile's inline remote table is no longer read: move it under `[remotes.<name>]`"), with no session started (`railway R6`). It never falls back to local: running a remote profile's command on this machine could do the wrong thing in the wrong place. A restore of a zone with a session record attaches it on its recorded remote, resolved by name with that remote's current keys, whatever its profile now names (so a profile that is now `Unusable` doesn't stop it); when no remote has the recorded name, the zone gets the same refusal, `Refusal::Remote(RemoteProblem::Unknown(name))`, shown in the zone, nothing is started or attached, and the session stays detached on its host. A zone that only shows the refusal isn't recorded again (as for a failed attach today). A zone with no session record restores as its profile says, refused if that profile is `Unusable`.

### 4. The name is the endpoint (the user's decision of 2026-12-18, replacing D5.3; `types R3`, `R4`, `process R15`)

D5.3 kept the endpoint structural (the target's host, user, port, identity file and SSH arguments). The user replaced it on 2026-12-18: "Let's use name as the identity and show a warning on rename. It's an edge case so I didn't want to complicate things for it." So a remote's identity is its name:

```rust
/// A `[remotes.<name>]` key: non-empty. The identity of a remote endpoint.
pub struct RemoteName(String);

pub enum Host {
    Local,
    /// `target` is how to reach it, as the remote's keys said when this
    /// `Host` was resolved; it is not part of the identity.
    Remote { name: RemoteName, target: RemoteTarget },
}
```

`Host`'s `PartialEq` and `Hash` go through `identity()`, which is now `Local` or `Remote(&RemoteName)`: the per-field `Identity::{Ssh, Container}` and its "every field is named" rule go. `RemoteTarget::endpoint()` goes too: it cleared the keys that weren't identity before a target was recorded or compared, and a target is now neither. `connect_at_launch`, `attachments_dir` (and `remotes-default-directory`'s `cwd`) stay on `Remote`, out of `Host`'s identity because nothing but the name is in it. `Host::name()` (messages, `dev@A8:2222`) still reads the target; showing the remote's name there stays an open question.

Everything that records or keys a remote uses the name:

- **`session.toml`:** `TabState.remote` and `ZoneNodeState.remote` (and `ZoneRecord.remote`) record `remote = "A8"`. `RecordedRemote` becomes `{ Named(RemoteName), Unread }`: a string is `Named`; anything else, such as the target table an earlier build wrote, is `Unread`, the skip variant it already has (`process R15`), so the rest of the file loads. An `Unread` zone restores as its profile says, its directories not reused (today's rule for an unread remote).
- **`recent-dirs.toml`:** one list per `Host`, now per name, each entry's `remote` the name. An earlier build's entries (target tables) are `Unread` and skipped, and the next write drops them: recent directories start fresh once. The file's `version` doesn't change: an older build reading a name sees an `Unread` entry and skips it the same way.
- **The agent options file:** each conversation's `remote` is the name; earlier entries are `Unread` and not found, so remembered options start fresh once.
- **Connections:** `server::client`'s registry is keyed by `Key::Remote(name, target)`: one connection per remote and the keys it was opened with. Two names for one host are two connections (accepted by the user). Changing a remote's keys under its name keeps its identity for every recorded thing, while open tabs keep the connection they opened on ("A tab stays on its host") and new tabs get one with the new keys; the old one ends with its last tab.
- **Client tokens:** `host_token` hashes the connection's registry key, the name and the target (`Key::Remote(name, target)`), not the name alone. A core gives a newer `HELLO` the sessions of the older client with the same token (`take_over`), so two live connections must never share one. Two names for one host get different tokens (the case the token exists for), and so do one name's old and new keys while open tabs still hold the old connection: with one token they would take each other's sessions over in a loop, as the old relay reconnects and takes them back. The token is internal and per process; nothing recorded or keyed by identity depends on it. The invariant ("a client token belongs to one connection key") is in `docs/architecture/process-architecture.md`.
- **The hosts list:** `server::hosts::Hosts`' entry for a name follows the newest connection's keys (`Hosts::apply` sets the entry's `Host` on any report that isn't stale), so the sessions palette and the Usage section look their connection up (`client::existing`) with the keys it reports under, not an older connection's.
- **A zone with nothing running has no endpoint.** A zone that only shows why its profile was refused (`Terminal::message`, `Origin::Message`) holds this machine as a stand-in `Host`, since a zone's host isn't optional. The stand-in is never inherited: `Zone::inherited_host` is `None` for it, and `split_host` and `split_target` take the split zone's host as `Option<&Host>`, resolving the profile afresh (`Host::of`) for `None`. Otherwise a refused zone whose profile was fixed since would run it here (`types R8`). With `Some(host)` and the zone's own profile the split stays on `host` whatever the profile names now, even a remote that is gone (`types R8`, "A tab stays on its host").
- **The sessions palette** groups by `Host`, so by name; a host behind two names that both connect lists its sessions under each.
- **The Usage section** asks each `Host` it lists, now one per name. The ledger lives in the host's terminal server and is keyed by agent profile, not by endpoint, so a rename doesn't lose totals: they show under the new name. A host behind two names is asked twice and counted twice in the sum (the two-connections edge case, accepted).

A rename is therefore a new endpoint. Renaming in the settings dialog warns first (decision 11); renaming by hand in `config.toml` has the same effect with no warning, since Brindle never sees the old name go. The alternative, the structural endpoint (D5.3), kept rename free but made the name a label only; the user chose the simpler identity.

### 5. Connecting at launch (D5.4, D5.5)

`eager_hosts(config)` returns the endpoint of every `[remotes.<name>]` with `connect_at_launch = true`, referenced by a profile or not, one `Host` per remote (two names for one host both connect, decision 4). An unreferenced remote connecting is its own setting, not a profile's; the alternative (only referenced remotes) would leave a remote's switch doing nothing with no sign why. An old inline table's `connect_at_launch` is not read (decision 2).

`attachments_dir` is read from the resolved remote (`agent/spawn.rs`). On a terminal profile it changes nothing, as today.

### 6. Config edits (`process R15`; `configuration` "Writes from Brindle preserve the file")

In `config_edit.rs`, mirroring the themes:

- `SaveRemote { original: Option<String>, name: String, remote: Remote }` writes `[remotes.<name>]` with blank optional keys absent and `connect_at_launch` only when on. With `original = Some(old)` and `old != name` (planned only once the rename warning is confirmed, decision 11) it renames the table in place (its comments kept) and rewrites every profile's `remote = "old"` to `remote = "name"`, in the same write.
- `DeleteRemote { name }` removes the table. The edit is planned only when no profile names it; `RemotesState` refuses first (decision 8), and the edit re-checks the file's text it is applied to, returning `EditError::InUse(profiles)` if the file changed underneath.
- `write_profile` writes `remote = "name"` for a named remote and removes `remote` for `none`; either replaces an old inline table. It never writes a table.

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

### 11. Renaming warns first (the user's decision of 2026-12-18; `fcis R1`)

Since the name is the identity (decision 4), Save on a saved remote whose Name changed doesn't write at once. `RemotesState::save` returns

```rust
pub enum SaveCheck {
    Save(ConfigEdit),
    /// The name changed: the edit waits for Rename.
    Rename { from: RemoteName, to: RemoteName, edit: ConfigEdit },
}
```

and the section shows, in place of the editor's buttons, an `Alert` (default variant) titled "Rename `A8` to `lab`?" saying what won't carry over: tabs and zones on `A8` (open ones included, once Brindle restarts) won't be restored, and `A8`'s recent directories and remembered agent options stay with `A8`; usage totals are kept (they are kept on the host by profile). Profiles naming `A8` are changed to `lab` in the same write. Its buttons are **Rename** (`default`), which applies the held edit, and **Cancel** (`outline`), which returns to the editor with the new name still unsaved. A new remote, or an edit keeping the name, saves without it. The fields stay editable while the warning waits, and any edit drops the held rename (the warning was about the fields as they were): Save asks again about the name then in the field, and Rename never writes a name nobody was warned about. This is the delete confirmation's pattern (decision 8, an inline `Alert` with two Buttons); both move to an Alert Dialog when `ui-alert-dialog` lands. The warning doesn't count restored tabs or recent directories: it would need the state files, which the dialog's pure model doesn't read, and the text holds whether or not there are any.

A hand edit of `config.toml` that renames a remote (and its profiles) has the same effect with no warning.

### 9. The profile editor (`settings-dialog` "Remote target in the profile editor")

The remote block becomes one **Remote** `Select`: `none` and each named remote by name. Choosing a name shows the remote's target text as a `FieldDescription` and an **Edit remote** button that opens it in the Remotes section (leaving the profile editor only when it has no unsaved edits, as "Dialog sections" says). Today's inline fields (type, host, user, port, identity file, SSH arguments; engine, container; Connect at launch) leave the profile editor, and so does `Attachments`: all of them are edited in the remote editor, for agent and terminal profiles alike.

A profile whose file has an old inline table opens with no remote chosen and a `FieldError` on the choice: "the inline remote table is no longer read; define it under Remotes and choose it here". Save stays unavailable until the user picks `none` or a name; saving then replaces the table (decision 6). The editor never shows the table's keys, since they aren't read; the user copies them from the file. The alternative, pre-selecting `none`, would let one unrelated save turn a remote profile local.

`profiles.rs` is a pre-rule file (`design R5` exceptions): the changed block composes `brindle-ui` (`Select`, `Button`, `FieldDescription`, `FieldError`) and sets no new styling; the file joins `agent_views_compose_only` only when it is rewritten, not here.

### 10. The profile list shows the remote

A profile row shows its remote's name (`A8`) beside its name (today it shows `ssh:A8`). A profile naming an undefined remote shows `A8 (not defined)`, and one with an old inline table shows `inline table (not read)`.

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The Remotes section's list of remotes: one row per remote, its name, `ssh:A8`, `used by 2 profiles`, the selected row marked, up/down to move | no counterpart: shadcn/ui has no selectable list (listbox) at the pinned reference; the Profiles and Theme lists are pre-rule custom views | **approved gap G34 (the user, 2026-12-18, the proposed Item list over a `Command` list):** an `ItemGroup` of `Item`s (https://ui.shadcn.com/docs/components/item), size `Sm`, title the name, description the target, an outline `Badge` (https://ui.shadcn.com/docs/components/badge) for `used by N` at the row's end (`brindle-ui`'s Badge has no secondary variant), the selected row the `Muted` variant, the group taking the `listbox` role and each item `option` with its selected state and its place in the set through `a11y::Semantic`. **Brindle additions (G34, `design R8`, `R9`):** `ItemGroup::listbox` and `Item::option` (with `ItemOption`), named in `item.rs`'s module doc and listed in `ui/README.md`. The `Command` list was rejected: listbox semantics, but a search model the list doesn't need. An empty list is shadcn's `Empty` (https://ui.shadcn.com/docs/components/empty), no gap |
| The remote editor's fields | Field (`Field`, `FieldLabel`, `FieldDescription`, `FieldError`), https://ui.shadcn.com/docs/components/field; Input, https://ui.shadcn.com/docs/components/input; Select, https://ui.shadcn.com/docs/components/select; Switch, https://ui.shadcn.com/docs/components/switch | none |
| Save, Discard, New, Edit, Delete, Edit remote | Button (`default`, `outline`, `destructive` for Delete), https://ui.shadcn.com/docs/components/button | none |
| The delete confirmation | Alert, https://ui.shadcn.com/docs/components/alert, with two Buttons, as the profile and theme lists confirm today | constraint: an Alert Dialog (https://ui.shadcn.com/docs/components/alert-dialog) is the reference for a confirmation, but `brindle-ui` has none until `ui-alert-dialog` lands (proposal stage); the section moves to it then |
| "In use" refusal | Alert (`destructive`), https://ui.shadcn.com/docs/components/alert | none |
| The rename warning with Rename and Cancel | Alert (default), https://ui.shadcn.com/docs/components/alert, with two Buttons, as the delete confirmation | constraint: the reference for a confirmation is an Alert Dialog (https://ui.shadcn.com/docs/components/alert-dialog), which `brindle-ui` lacks until `ui-alert-dialog` lands; the warning moves to it then |
| The profile editor's Remote choice, the remote's target text and the inline-table error | Select, FieldDescription and FieldError, as above | none |
| The section in the section list | Tabs (vertical), https://ui.shadcn.com/docs/components/tabs, as the dialog's other sections | none |

## Risks / Trade-offs

- [`Profile.remote`'s type changes, touching every consumer listed in Context] → one resolver (`profile_remote`), and `Host::of` returning a `Result`, so the compiler finds each site; nothing else learns of names.
- [A user edits `[remotes.A8]`'s host while tabs run there] → as today for a profile's target ("A tab stays on its host"): open tabs stay, new tabs go to the new host.
- [**Breaking:** every profile with an inline table stops launching until its file is edited] → accepted by the user, the only consumer (2026-12-18). The finding names each profile and says what to write; the refusal names the reason in the tab; nothing runs locally by mistake. Sessions recorded before the upgrade aren't reattached by their record (decision 4) and stay detached on their hosts, reachable from "Attach Session…" once the remote is defined. The proposal's "Your config edit" shows the edit.
- [The same inline table in many profiles] → one `[remotes.<name>]` table, named by each; the finding names every profile still to edit.
- [An older build reading the new file] → see Migration Plan.
- [**Breaking:** the state files change form] → `session.toml`, `recent-dirs.toml` and the agent options file record a remote by name; what an earlier build recorded (a target table) is `Unread`, so remote tabs restored from before the upgrade don't reattach by their record (they restore as their profile says, their directories dropped), and recent remote directories and remembered remote agent options start fresh. Accepted by the user, the only consumer; no migration reader.
- [A rename loses restore, recent directories and option memory for the old name] → the dialog warns before it writes (decision 11); a hand rename doesn't warn. The user chose this over the structural identity as an edge case.
- [Two names for one host are two connections, two tokens and two Usage cards, counted twice in the sum] → accepted as an edge case (decision 4).
- [A rename races a hand edit of the file] → every edit plans against the text it is applied to (as `SaveTheme` does); a reference that changed underneath is left as the file has it.

## Migration Plan

No state file migrates, and no code migrates the config. Old config files load, with a finding per inline table and those profiles' launches refused; the user moves each table under `[remotes.<name>]` by hand (proposal, "Your config edit"). Old state files load, their recorded remote targets read as `Unread` (decision 4), so remote restore records, recent remote directories and remembered remote options are lost once. Rollback to an older Brindle: a config using `[remotes]` or `remote = "name"` is an unknown key and a wrong type there, so the older build falls back to defaults and shows why (`process R15`), as for any newer key; the user's file is untouched. An older build reading the new state files reads each recorded name as its own `Unread` (its `RecordedRemote` parses only a target table), so those files load there too.

## Open Questions

- Should the sessions palette's endpoint groups, the Usage section's host cards and the agent breadcrumb's host prefix show the remote's name, now that it is the identity, in place of `user@host` (`Host::name()`)? Recommended later, in its own change; it changes no stored state.
