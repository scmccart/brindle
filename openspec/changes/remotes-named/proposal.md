# Proposal

**Depends on:** nothing unbuilt. It reshapes the remote target of `remote-connections` (archived 2026-11-02) and the profile editor's remote block of `remote-settings-and-drop-detach` (archived 2026-11-02) as they are on main.
**Next:** `remotes-default-directory` adds a remote's default directory (`cwd`) as a key of the remote table this change introduces, and `profiles-ask-directory` builds on both. `agents-billing-plan` restates `settings-dialog` "Agent profile fields" with the attachments field as this change leaves it, so this change is archived first.

**Status: proposal, design, specs and tasks written; decided overnight 2026-12-17, for the user's review.** Decisions D5.1 to D5.5 of the feedback batch are the design: `[remotes.<name>]` keyed tables and `remote = "<name>"` on a profile; inline tables still read, with a config finding and a "Move to Remotes" action, never rewritten on load; the endpoint identity stays structural, so nothing on disk migrates; a missing remote is a finding and a refused launch; deleting a remote in use is refused. The remote list is a gap to approve (design, "Design system", G34).

## Why

A remote is configured today as an inline `remote = { … }` table on each profile. Three profiles on one host repeat the same host, user, port and `ssh_args`; changing the port means editing each; and the keys that belong to the host rather than to a profile (`connect_at_launch`, `attachments_dir`, and soon a default directory) have nowhere of their own. The user asked for remotes as their own entries, with their own settings screen, that profiles pick by name.

## What Changes

- The config gains `[remotes.<name>]` tables. Each holds today's remote keys (`type`, the SSH or container keys, `connect_at_launch`, `attachments_dir`). A profile names one with `remote = "<name>"`.
- A profile's inline `remote = { … }` table is still read and works as before; the config line names it with a suggestion to move it to `[remotes]`. Brindle never rewrites `config.toml` on its own.
- A profile naming a remote that isn't defined is a config finding, and its launch is refused in the tab ("remote `gone` isn't defined"); the profile never silently runs locally.
- The endpoint is still the remote's target (host, user, port, identity file, SSH arguments; engine, container, user), never its name. `session.toml`, `recent-dirs.toml`, the agent options file, open connections and client tokens are unchanged and nothing migrates; two names for one host share one connection.
- `connect_at_launch` on a remote connects at launch whether or not a profile names it.
- The settings dialog gains a **Remotes** section after Profiles: a list of the remotes (name, `ssh:host` or `container:name`, how many profiles use it) and an editor with today's remote fields. Renaming a remote rewrites every profile that names it; deleting a remote that a profile names is refused, listing those profiles.
- The profile editor's remote block becomes one **Remote** choice: `none`, each named remote, and `inline (…)` for a profile that still has an inline table, with a **Move to Remotes** button that writes a `[remotes.<name>]` table and replaces the inline table with its name.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `remote-connections`: the remote target is defined under `[remotes.<name>]` and named by profiles, inline tables still read; a remote's keys; connecting at launch covers every remote, and its retry rule becomes a requirement of its own (same meaning, split for the strict check's length limit); a remote's name isn't its endpoint (which covers restore, recent directories and option memory, so `session-restore` keeps its text); a profile naming an undefined remote.
- `profiles`: "Remote target" names a remote; the attachments directory is a key of the remote; a named remote's edit reaches new tabs as a profile's does.
- `configuration`: findings for an inline remote table and an unknown remote name.
- `settings-dialog`: the Remotes section (list, editor, save, rename, delete, names); the section order; the profile editor's Remote choice and Move to Remotes; the profile list shows the remote's name; validation and the attachments field move to the remote editor.

## Impact

- `brindle`: `src/config.rs` (`Config.remotes`, `RemoteRef`, resolving a profile's remote with findings), `src/server/host.rs` (`Host::of` from the resolved target; identity unchanged), `src/reattach.rs` (`eager_hosts` reads every remote), `src/config_edit.rs` (`SaveRemote`, `DeleteRemote`, `MoveRemote`; `write_profile` writing a name), `src/settings_dialog.rs` (`Section::Remotes`), `src/settings_dialog/remotes.rs` (new pure state) and its view, `src/settings_dialog/profiles.rs` (the Remote choice), every consumer of `Profile.remote` (`session.rs`, `agent/spawn.rs`, `workspace/launch.rs`, `picker/sessions.rs`, `settings_dialog/usage_model.rs`).
- `brindle-ui`: only once G34 (the remote list) is answered, and only if the answer needs a Brindle addition.
- No wire, holder, core or state-file change.
- Docs: README "Remote hosts and containers" (the `[remotes.<name>]` form first, the inline form as still read), `assets/default-config.toml` comments, `docs/code-map.md` (`config.rs`, `settings.rs`'s dialog sections, `server/host.rs`), `docs/reference/debug-hooks.md` (the Remotes section's dump), `ui/README.md` (G34 once answered).
