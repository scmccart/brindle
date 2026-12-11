# Proposal

**Depends on:** `agents-clear-rename` (PR #238, open on 2026-12-11), whose list filter already folds a Windows directory's separators and case and reads Antigravity's `/C:/…` form. This change replaces that filter's comparison with the shared one and keeps its capture test, so it lands after #238.
**Coordinates with:** `agents-session-list` (archived; its filter on a listing's directories, flag 9), `agents-directory-picker` (archived; a chosen directory, `cwd_required`, and the recent directories list), and `port-to-macos` (which adds no path style: macOS is POSIX).
**Next:** nothing depends on it.

## Why

Brindle compares and passes on directories as the person wrote them. On Windows, `brindle agent -d C:/tmp/air7/proj` started Claude, and its conversation list read "no earlier conversation in C:/tmp/air7/proj". Claude's `session/list` did return that directory's conversations, under `C:\tmp\air7\proj`. With `-d C:\tmp\air7\proj` the same run found them (`agents-air-extensions`' design, "A real Claude zone on Windows").

Four places decide whether two directories are one, and they disagree:

- The server's list filter (`remote-agent/src/acp/reduce/list.rs`, `same_dir`). On `main` it drops a trailing separator and compares the rest byte for byte. `agents-clear-rename` makes it fold `\` and `/`, case, and the `/C:/…` form when the text starts with a drive letter, whatever the host.
- The app's choice of the zone that lists for a pane (`src/agent/conversations.rs`, `same_dir`) drops a trailing separator and nothing else.
- The recent directories list (`src/recent_dirs.rs`, `same`) and the directory palette (`src/agent/directory.rs`, `same`) each fold case and separators in the Windows style, with their own copy of the code.

The agent itself is given whatever spelling came in, and may record a conversation under it, so a later list from another spelling misses it.

## What Changes

- **One normal form, in `brindle-term-core`.** A pure function beside `PathStyle` writes an absolute directory one way for its style. Windows: `\` separators, an upper-case drive letter, `.` and `..` resolved as Windows resolves them, no repeated or trailing separator except at a drive's root, `/C:/…` read as `C:\…`, and `\\?\C:\…` read as `C:\…`. POSIX: no repeated or trailing separator except `/`, and `.` dropped; `..` is left alone, since `a/link/..` isn't `a` when `link` is a symbolic link. Nothing reads a file system, so a remote host's path works the same.
- **One comparison, shared.** Two directories are one when their normal forms are equal, without case in the Windows style. The server's list filter, the app's lister choice, the recent directories list and the directory palette use it in place of their own.
- **What the agent is given.** The server writes the directory in its host's normal form before it starts the agent, so `session/new`, `session/load`, `session/resume` and `session/list` carry it, from a client of any build.
- **What the app keeps and shows.** An agent zone's directory, the conversations palette's title and message, and the recent list hold the normal form, `~` kept where Brindle shows it today. A terminal's reported directory is written in the normal form where an agent takes it up (a split, a list from a shell); what a terminal reports, and where a terminal tab starts, are unchanged.
- No wire change, no config key and no state file format change. A conversation recorded under an older spelling is matched by the comparison alone.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-sessions`: the directory an agent is given is in its host's normal form, and a listing's conversations match the session's directory however the agent spells it.
- `agent-zones`: an agent zone's directory, the lister choice, the conversations palette and the recent directories treat two spellings of one directory as one, and show the normal form.

## Impact

- `term-core/src/directory.rs` (new): the normal form and the comparison, unit-tested in both styles.
- The helper: `remote-agent/src/server/platform/piped.rs` (`agent_dir`), the seams' `agent_directory` and `required_directory` and a `PATH_STYLE` item on each platform, `server/core/agents.rs` (a continued conversation's directory), `acp/reduce/list.rs` and the session's path style in `acp/reduce/mod.rs`.
- The app: `src/agent/spawn.rs`, `src/agent/conversations.rs`, `src/agent/directory.rs`, `src/recent_dirs.rs`, and the workspace code that calls them.
- Docs: `docs/code-map.md` (term-core, the helper's agent sessions, `recent_dirs.rs`), `docs/reference/windows.md` (a directory is compared through the shared function, never `Path`), and a manual check of a real Claude zone on Windows.
- The `agent-sessions` and `agent-zones` specs gain requirements for a directory written another way.
