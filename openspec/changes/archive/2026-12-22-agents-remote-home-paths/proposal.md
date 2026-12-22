## Why

Picking `~/src/garden` on a remote from the directory palette's list leaves the agent zone with a red `git error`: the zone keeps the `~` path and asks the host for its git state, and the host refuses a path that isn't absolute. The same directory typed and confirmed is recorded expanded, so the same place shows as `A8:/home/u/src/garden` one time and `A8:~/src/garden` another, and can be listed twice as recent. The user wants home directories to stay `~`.

## What Changes

- A zone asks for git state only with a directory's full path: its own when absolute, else the directory its conversation reports, and until there is one the `~` expanded with the home its host says. This works with terminal servers already running.
- The terminal server says its home directory when a client connects (an optional field of `WELCOME`, protocol 4).
- With it, a directory under a remote's home shows with `~` everywhere an agent zone names one: the breadcrumb, the directory palette, and the conversations palette. The breadcrumb's tooltip has the full path.
- Tab in the directory palette keeps `~` in the text.
- `~/src/api` and `/home/u/src/api` on one host are one recent directory.
- A `~` path on a remote stays as typed or picked: the home a host says only shows and compares directories, and is never written into the one an agent starts in or that is saved.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones` (`openspec/specs/agent-zones/spec.md`): the directory palette's rows and completion use the host's home; new requirements for how a remote's directories are shown, for a host that hasn't said its home, and for git state in a directory written with `~`.
- `terminal-server` (`openspec/specs/terminal-server/spec.md`): the core says its home directory in `WELCOME`.

## Impact

- `remote-protocol/src/client.rs` (`Welcome.home`), its transcripts and fuzz seeds.
- `remote-agent/src/server/core/clients.rs` (fills it) and `policy.rs`.
- `src/server/client/connection.rs`, `session.rs`, and `src/server/mod.rs` (keep and expose it).
- `src/directory_palette.rs`, `src/recent_dirs.rs`, `src/agent/conversations.rs`, `src/agent/mod.rs`, `src/agent/view.rs`, `src/agent/model/git.rs`, and `src/workspace/directory.rs`.
- `README.md`, `docs/code-map.md`. No config change, no new dependency, no key.
- Existing terminal servers keep working; the `~` display on a remote needs the new helper there, the git fix doesn't.
