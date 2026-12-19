# Proposal

**Depends on:** `remotes-named` (proposal, for the user's review): the new key goes on its `[remotes.<name>]` table. Build that first.
**Next:** `profiles-ask-directory` asks for a zone's directory in the directory palette, pre-filled with the default this change resolves. It modifies `agent-zones` "When an agent profile asks for its directory" and `zones` "New zone profile and working directory" as this change leaves them, so this change is archived first.

**Status: proposal, design, specs and tasks written; decided overnight 2026-12-17, for the user's review.** Decisions D6.1 and D6.2 of the feedback batch are the design: the client sends `~` when nothing else names a directory (no wire change), a stale local `cwd` falls back to home too, and a remote's `cwd` is a default that the profile's `cwd`, a requested directory and following the active zone all override.

## Why

A remote terminal opened with no directory starts in `/`, not the home directory. With nothing to send, Brindle sends no directory; the remote holder was daemonized with `chdir("/")`, and the shell inherits it. A local profile whose `cwd` no longer exists lands in the holder's directory too. And a remote has no place to say where its zones should start: the user asked that a remote can set a default directory, which a profile can override, and which itself defaults to `~`.

## What Changes

- A remote under `[remotes.<name>]` takes `cwd` (`remotes-named` drops inline remote tables, so there is no other place for it): the directory its zones start in when nothing else names one. It defaults to `~` and is read on the remote host, so it must be absolute or start with `~`; any other value is a config finding and `~` is used. It is not part of the endpoint.
- One order decides where a new zone starts: a requested directory (`-d`, the directory palette, a restore's record, a split's zone) > the active zone's directory on the same host (when the profile sets no `cwd`) > the profile's `cwd` > the remote's `cwd` > `~`. A remote's `cwd` is a default, not a pin: it never stops a zone following the active zone or an agent profile asking for its directory.
- A remote terminal with no directory starts in the home directory: Brindle sends `~`, which every released terminal server already expands. A restored remote zone with no recorded directory and a split onto another host take the same path.
- A local profile whose `cwd` isn't a directory starts in the home directory, not the terminal server's own directory.
- The agent directory palette lists a remote's `cwd` (when it isn't `~`) as a row marked `remote directory`, after the active zone's row; the window's first agent tab and `brindle agent` without `-d` start there.
- The Remotes section's editor gains a "Default directory" field.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `remote-connections`: a remote's default directory; a remote program with no directory starts in the home directory.
- `tabs`: "Working directory inheritance" ends in the remote's default directory before home; a profile directory that is gone falls back to home.
- `agent-zones`: the first tab of an agent profile starts in its default directory; the palette's rows gain the remote directory (the row order becomes a requirement of its own, same meaning, split for the strict check's length limit).
- `zones`: "New zone profile and working directory": a split onto a remote with a default directory starts there rather than in home (its last sentence, what a zone's working directory is, becomes "A split zone's working directory", same meaning, split for the strict check's length limit).
- `settings-dialog`: the remote editor's Default directory field.

## Impact

- `brindle`: a new pure `src/start_dir.rs` (the order as one function, unit-tested), `src/config.rs` (`Remote.cwd`, its finding, on `Remote`, outside the endpoint, which `remotes-named` makes the remote's name), `src/server/client/relay.rs` (`SpawnRequest::remote` sends the resolved directory, never `None`), `src/terminal/mod.rs` (`spawn_request`, `with_checked_dir` falling back to home), `src/session.rs` (`resolve_cwd`), `src/workspace/launch.rs`, `src/zone_tree.rs`, `src/agent/spawn.rs`, `src/agent/directory.rs` (the remote directory row), the Remotes section's model and view.
- No wire, holder or core change: `~` is already expanded by every released core and holder.
- Tests: the pure order's table tests, `with_checked_dir`'s updated tests, a new remote e2e case.
- Docs: README's remote section (`cwd` on a remote), `docs/code-map.md` (`start_dir.rs`, the new-tab directory), `assets/default-config.toml`.
