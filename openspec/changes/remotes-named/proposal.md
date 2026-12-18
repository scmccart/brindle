# Proposal

**Depends on:** nothing unbuilt. It reshapes the remote target of `remote-connections` (archived 2026-11-02) and the profile editor's remote block of `remote-settings-and-drop-detach` (archived 2026-11-02) as they are on main.
**Next:** `remotes-default-directory` adds a remote's default directory (`cwd`) as a key of the remote table this change introduces, and `profiles-ask-directory` builds on both. `agents-billing-plan` restates `settings-dialog` "Agent profile fields" with the attachments field as this change leaves it, so this change is archived first.

**Status: proposal, design, specs and tasks written; decided overnight 2026-12-17, for the user's review; D5.2 replaced by the user's decision of 2026-12-18.** Decisions D5.1, D5.3, D5.4 and D5.5 of the feedback batch are the design: `[remotes.<name>]` keyed tables and `remote = "<name>"` on a profile; the endpoint identity stays structural, so nothing on disk migrates; a missing remote is a finding and a refused launch; deleting a remote in use is refused. D5.2 (inline tables still read, with a finding and a "Move to Remotes" action) was replaced on 2026-12-18: the user is the only consumer and asked for the breaking change, so inline `remote = { … }` tables are no longer read, with no compatibility reader, migration or move action, and the user edits the config by hand. The remote list is a gap to approve (design, "Design system", G34).

**BREAKING:** a profile's inline `remote = { … }` table stops working. The implementation PR's title takes `!` (for example `feat(remotes)!: name remotes under [remotes.<name>]`).

## Why

A remote is configured today as an inline `remote = { … }` table on each profile. Three profiles on one host repeat the same host, user, port and `ssh_args`; changing the port means editing each; and the keys that belong to the host rather than to a profile (`connect_at_launch`, `attachments_dir`, and soon a default directory) have nowhere of their own. The user asked for remotes as their own entries, with their own settings screen, that profiles pick by name.

## What Changes

- The config gains `[remotes.<name>]` tables. Each holds today's remote keys (`type`, the SSH or container keys, `connect_at_launch`, `attachments_dir`). A profile names one with `remote = "<name>"`.
- **BREAKING:** a profile's `remote` is only a name. An inline `remote = { … }` table is no longer read: it is a config finding saying to move it under `[remotes.<name>]`, the rest of the file loads, and the profile's launches are refused in the tab with that reason, as for an unknown name; it never silently runs locally. Brindle never rewrites `config.toml` on its own, and offers no move action.
- A profile naming a remote that isn't defined is a config finding, and its launch is refused in the tab ("remote `gone` isn't defined"); the profile never silently runs locally.
- Restored tabs and zones with a session record still reattach on their recorded endpoint, whatever their profile's `remote` now says.
- The endpoint is still the remote's target (host, user, port, identity file, SSH arguments; engine, container, user), never its name. `session.toml`, `recent-dirs.toml`, the agent options file, open connections and client tokens are unchanged and nothing migrates; two names for one host share one connection.
- `connect_at_launch` on a remote connects at launch whether or not a profile names it.
- The settings dialog gains a **Remotes** section after Profiles: a list of the remotes (name, `ssh:host` or `container:name`, how many profiles use it) and an editor with today's remote fields. Renaming a remote rewrites every profile that names it; deleting a remote that a profile names is refused, listing those profiles.
- The profile editor's remote block becomes one **Remote** choice: `none` or a named remote. A profile with an inline table opens with no remote chosen and an error saying the table is no longer read; saving needs a choice and replaces the table. The Attachments field leaves the profile editor for the remote editor.

## Your config edit

Before (no longer read; the profile's launches are refused until it changes):

```toml
[[profiles]]
name = "A8 shell"
remote = { type = "ssh", host = "A8", user = "ubuntu", connect_at_launch = true, attachments_dir = "/data/brindle" }
```

After (the same keys move to a named table, and the profile names it):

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

Profiles that had the same inline table name the same remote. Since the endpoint is the target, not the name, restored sessions, recent directories and remembered agent options carry over.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `remote-connections`: the remote target is defined under `[remotes.<name>]` and named by profiles, inline tables no longer read (**BREAKING**); a remote's keys; connecting at launch covers every remote, and its retry rule becomes a requirement of its own (same meaning, split for the strict check's length limit); a remote's name isn't its endpoint (which covers restore, recent directories and option memory, so `session-restore` keeps its text); a profile naming an undefined remote or holding an inline table.
- `profiles`: "Remote target" names a remote and only a remote (**BREAKING**); the attachments directory is a key of the remote; a named remote's edit reaches new tabs as a profile's does.
- `configuration`: findings for an inline remote table (no longer read) and an unknown remote name.
- `agent-zones`: "Opening an agent zone"'s remote example names a remote instead of an inline table (same behaviour).
- `settings-dialog`: the Remotes section (list, editor, save, rename, delete, names); the section order; the profile editor's Remote choice; the profile list shows the remote's name; validation and the attachments field move to the remote editor, so "Agent profile fields" no longer lists it.

## Impact

- **BREAKING** for config files: every profile with an inline `remote = { … }` table must be edited by hand ("Your config edit"). The user, the only consumer, chose this on 2026-12-18.
- `brindle`: `src/config.rs` (`Config.remotes`, `RemoteRef`, resolving a profile's remote with findings), `src/server/host.rs` (`Host::of` from the resolved target; identity unchanged), `src/reattach.rs` (`eager_hosts` reads every named remote), `src/config_edit.rs` (`SaveRemote`, `DeleteRemote`; `write_profile` writing a name), `src/settings_dialog.rs` (`Section::Remotes`), `src/settings_dialog/remotes.rs` (new pure state) and its view, `src/settings_dialog/profiles.rs` (the Remote choice), every consumer of `Profile.remote` (`session.rs`, `agent/spawn.rs`, `workspace/launch.rs`, `picker/sessions.rs`, `settings_dialog/usage_model.rs`).
- `brindle-ui`: only once G34 (the remote list) is answered, and only if the answer needs a Brindle addition.
- No wire, holder, core or state-file change.
- Docs: README "Remote hosts and containers" (the `[remotes.<name>]` form only, with a note that inline tables are no longer read and the before/after edit), `assets/default-config.toml` comments, `docs/code-map.md` (`config.rs`, `settings.rs`'s dialog sections, `server/host.rs`), `docs/reference/debug-hooks.md` (the Remotes section's dump), `ui/README.md` (G34 once answered).
