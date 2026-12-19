# Proposal

**Depends on:** `remotes-default-directory` (built and archived, #296), which resolves the default directory the palette offers first, and through it `remotes-named`. Build those first. This change modifies `agent-zones` "When an agent profile asks for its directory" and `zones` "New zone profile and working directory" as `remotes-default-directory` leaves them (its delta's text, restated with `ask_cwd`), so that change is archived first.
**Next:** nothing depends on it.

**Status: reviewed and tiered by the user on 2026-12-18; design matched to main as it is after `remotes-default-directory` (#296) and `remotes-named` (#295) landed (design.md, "Matched to main").** Decided overnight 2026-12-17. Decisions D7.1 to D7.3 of the feedback batch are the design: a profile key `ask_cwd` that opens the existing directory palette, generalized out of `agent/`, before a zone of the profile starts, with the resolved default directory first; restored zones and the window's first tab never ask; a chosen directory that is gone is refused through a new `cwd_required` on the terminal `SPAWN`, amending protocol 4 in place.

## Why

The user asked that a profile can say it should prompt for the working directory each time one of its zones is launched, starting from the profile's or remote's default directory. Agent profiles ask today, but only when they set no `cwd`, and terminal profiles never do. A person who opens a project shell or an agent in a different checkout each time has to open it and `cd`, or keep one profile per directory.

## What Changes

- A profile takes `ask_cwd`. Absent keeps each kind's behaviour (an agent profile asks when it sets no `cwd`; a terminal profile never asks). `true` asks for every new zone of the profile, a tab or a split, even when it sets a `cwd`. `false` never asks; an agent profile then starts in its default directory (so `cwd = "~"` is no longer needed to stop the palette).
- Asking opens the directory palette that agent profiles use today, now for terminal profiles too, browsing the profile's host. The default directory comes first and is highlighted, so enter accepts it: the profile's `cwd` (marked `profile directory`), else the active zone's directory on that host, else the remote's `cwd` (marked `remote directory`), then recent directories and `~`. Escape opens no zone.
- The window's first tab, a restored or reattached zone, and `brindle terminal`/`brindle agent` never ask: they start in the default directory, as today.
- A directory chosen for a terminal is recorded as that host's recent directory, shared with agents.
- A chosen directory that is gone when the terminal starts is refused, not swapped for home: the terminal `SPAWN` gains an optional `cwd_required`, amending client protocol 4 in place (as `SPAWN_AGENT`'s was). The tab says the directory isn't there, naming it and the host.
- The profile editor gains "Ask for directory" (`default`, `always`, `never`).

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `profiles`: a profile says whether it asks for its directory.
- `agent-zones`: "When an agent profile asks for its directory" now applies to a profile that asks, and the new "An agent profile's ask_cwd" says when one does; the profile's directory as the palette's first row.
- `tabs`: a terminal profile that asks; a chosen directory that is gone when a terminal starts; terminal choices are recent directories.
- `zones`: "New zone profile and working directory" makes an exception for a profile that always asks, and a split of such a profile asks.
- `terminal-server`: a terminal start can require its directory.
- `settings-dialog`: the profile editor's Ask for directory field.

## Impact

- `brindle`: `src/agent/directory.rs` moves to `src/directory_palette.rs` (pure, Band 5); `src/workspace/directory.rs` (`ask_directory` for both kinds); `src/workspace/launch.rs` (`agent_start` becomes `zone_start` for both kinds, taking the profile's `AskCwd`, and `LaunchWith::Scripted` for a launch no person opened at the window); `src/main.rs` (`brindle terminal` without `-e` launches `Scripted`); `src/zone_tree.rs` (`split_dir`); `src/zone_view.rs` (a split's `DirectoryAsk` carries the split zone's directory); `src/start_dir.rs` (`Requested::Chosen`, `Source::Chosen`); `src/config.rs` (`Profile.ask_cwd`); `src/terminal/mod.rs`, `src/terminal/server.rs`, `src/server/client/connection.rs` and `src/server/client/relay.rs` (a chosen directory sent with `cwd_required`, refused in the tab); `src/settings_dialog/profiles.rs`.
- `brindle-remote-protocol`: `Spawn.cwd_required` (protocol 4, additive), two transcripts, the fuzz corpus.
- `brindle-remote-agent`: the core's `client_spawn` checks a required directory as `client_spawn_agent` does.
- Docs: README (asking for a directory), `docs/code-map.md` (`directory_palette.rs`, the launch decision), `remote-protocol/src/client.rs`'s protocol notes, `docs/reference/debug-hooks.md` if the palette's dump line gains the zone kind.
