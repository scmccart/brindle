# Proposal

**Depends on:** `agents-session-list` (the conversations palette, a palette that fills in as a server answers), `agents-file-mentions` (the core's bounded worker threads for file-system reads, `WELCOME`'s optional-request flags), `zones-mixed-tabs` (where a split's new zone runs and in which directory), implemented and archived.
**Next:** none named.

## Why

An agent works in one directory, and which one matters more than for a shell: it reads and edits that project, and its earlier conversations are listed per directory. Today an agent profile with no `cwd` opened from the window (a shortcut, the new-tab palette, the profile menu, ctrl-shift-t) always starts in the home directory: an agent tab never follows the active tab's directory (`workspace/launch.rs`'s `agent_cwd`), so the user who is in `~/src/api` in a shell gets an agent in `~`, and must quit it and run `brindle agent -d` instead. The user wants the window to ask.

## What Changes

- **A directory palette.** Opening an agent profile that has no `cwd`, from the window, opens a palette asking where the agent works, instead of a tab in the home directory. Its rows: the active zone's working directory first (when that zone runs on the profile's host), then the recent agent directories on that host, then the home directory. Enter opens the tab there; escape opens nothing.
- **Typing a path.** Text that starts like a path (`/`, `~`, and on Windows a drive letter) lists the folders it completes to on the profile's host, the typed path itself first, checked by that host's terminal server. Tab completes the highlighted row. A path that isn't a directory there can't be chosen.
- **Recent directories.** Every agent zone the user opens records its directory, per host, most recent first, without repeats, at most 20 per host, kept in a new state file, `recent-dirs.toml`, beside `session.toml`. A recent directory that is gone shows as not found and can't be chosen; ctrl-shift-delete forgets a row.
- **Splits ask only when they have nothing to inherit.** An agent split on the split zone's host keeps starting in that zone's directory; one on another host, or of a zone whose directory isn't known, asks.
- **No palette for a launch that names a directory or can't wait:** `brindle agent` (with or without `-d`), a profile with a `cwd` (`cwd = "~"` keeps today's behaviour), a restore, and the window's first tab.
- **A chosen directory must exist.** An agent started in a directory chosen in the palette is refused, with the directory named on the zone, if it isn't a directory when the agent starts, rather than started in the home directory.
- **The zone shows its directory** (user feedback, 2026-12-06): a muted, shortened path (`~/src/api`, with the host named for a remote: `A8:~/src/api`) in the prompt input's bottom row, at its end, before the Context trigger. Its tooltip gives the full path. It shows from the zone's first frame, and the dump gives it.
- **Client protocol 4 is amended** (unreleased): one client message (`FIND_DIRS`, 67), one reply (`DIRS`, 47), `WELCOME`'s `find_dirs` and `SPAWN_AGENT`'s `cwd_required`.

Not in this change: a palette for terminal profiles (they follow the active tab's directory); creating a directory; remembering directories per profile; a recent-directories list anywhere but this palette; asking from `brindle agent`; changing where the conversations palette lists.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: opening an agent profile asks for its directory; the directory palette, its rows, typing a path, recent directories, a gone directory.
- `zones`: an agent split with no directory to inherit asks.
- `agent-sessions`: a start whose directory is required.
- `terminal-server`: directory lookups on the server's host, and `WELCOME` saying the core takes them.
- `session-restore`: the recent-directories file in the state directory.
- `command-line`: `brindle agent` never asks, and the dump's directory palette line.

## Impact

- **`brindle-remote-protocol`** (`remote-protocol/src/client.rs`): `FIND_DIRS`, `DIRS`, `Welcome.find_dirs`, `SpawnAgent.cwd_required`, bounds; new fixtures, none edited; fuzzing.
- **`brindle-remote-agent`**: a pure `server/core/dirs.rs` (splitting a typed path, matching and bounding folder names); `finder.rs`'s workers take directory lookups too; `policy.rs`, `clients.rs`; `agents.rs` and `platform/piped.rs`'s `agent_dir` for a required directory. `process R8`'s stated exception names directory lookups.
- **`brindle`**: a pure `src/recent_dirs.rs` (the list and its file) and `src/agent/directory.rs` (the palette's model); `workspace/launch.rs` and `zone_tree.rs` (when to ask); a new `workspace/directory.rs` (the palette's shell); `workspace.rs`, `zone_view.rs`, `picker.rs` (`picker_complete` on tab), `actions.rs`, `session.rs` (the file's writer), `remote/local/connection.rs` (the lookup and its routing), `main.rs` (loading the file).
- **`brindle-ui`**: nothing new.
- **Tests:** unit tests of the pure modules; transcripts; real-role tests of the lookup and the required directory; e2e `agent-directory-*`, `remote-agent-directory` and `windows-agent-directory`. Existing cases that open an agent profile from the window without a `cwd` get one.
- **Docs:** `README.md`, `docs/code-map.md`, `CLAUDE.md` (the dump line, the manual checks), `docs/architecture/process-architecture.md` (R8).
