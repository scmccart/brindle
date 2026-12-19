# Proposal

**Depends on:** nothing unbuilt. It adds a dock row below the breadcrumb row of `agents-zone-breadcrumb` (archived 2026-12-11) and to the terminal server's optional requests of `agents-directory-picker` (archived 2026-12-06) as they are on main. Its MODIFIED requirements ("An agent zone shows its directory", "The directory is the breadcrumb's current item", "The breadcrumb keeps the conversation's end in view", "No prompt input in a subagent's conversation") are restated by no other open change (checked 2026-12-18), so no archive order binds it; they copy main's text.
**Next:** `agents-air-file-changes` (proposal only) summarises a turn's changed files, a different figure (a turn's edits, not the working tree against `HEAD`); the two stay separate. `agents-usage-antigravity` built the `run_bounded` seam item, its `Trees` and `ChildPlaces` first; this change reuses them.

**Status: reviewed and tiered by the user on 2026-12-18; built on `agents-usage-antigravity`, whose bounded runner it reuses** (`platform::run_bounded(program, args, dir, env, time, cap, trees)` returning `crate::program::RunOutcome`, the git kind already declared in `ChildPlaces`, runs in flight killed at the core's exit through `Trees`, and `process R8`'s end clause for workers that start a program), so task 1.2 reuses it rather than building a second one. Proposal, design, specs and tasks written; decided overnight 2026-12-17. Decisions D3.1 to D3.5 of the feedback batch are the design: agent zones only (terminal zones out of scope by the user's choice), in a row of its own directly below the breadcrumb row (G35, approved by the user 2026-12-18); the host's terminal server core runs `git` as a bounded worker (2 s) for local and remote hosts alike, with no git crate; the row shows the repository's name (unless the zone's directory is its top level; added by the user 2026-12-18), branch or detached commit, a linked worktree, ahead/behind, `+/−` lines and a dirty count, the rest in a hover card; refresh when each tool call finishes, on turn end, directory change and focus, at most one read started per directory every 5 s with a trailing read for triggers inside the window, scheduled per directory in the host's core (D3.4 revised by the user 2026-12-18, replacing a 30 s timer); `GIT_STATUS`/`GIT` gated by `WELCOME.git`, amending client protocol 4 in place.

## Why

An agent works in a git checkout, and the user wants to see, next to the `A8:~/src/api` label the zone already shows, which branch and worktree the agent is on and how far its work has moved the tree: commits ahead or behind, lines added and removed, files changed. Today that means switching to a shell and running `git status`, often on another host.

## What Changes

- An agent zone's dock gains a git row, directly below the breadcrumb row and above the prompt input (the dock's last row while a subagent shows), the same whichever conversation shows. It shows the repository's state as one line of small badges, cut from its end when narrow: the repository's top-level directory name, left out when the zone's directory is the top level (the breadcrumb then ends with it), the branch (or `detached` and the short commit), the linked worktree's name when the directory is in one, ahead and behind its upstream when nonzero, lines added and removed against `HEAD` when nonzero, and a dirty mark with the count of changed files.
- Hovering the row, or focusing it (one tab stop after the breadcrumb row), opens a hover card with the details: the repository's top-level path, the full branch and commit, the upstream, the worktree's and the main worktree's paths, staged, unstaged, untracked and conflicted counts, and when the state was read.
- The state is read on the host where the directory is, by that host's terminal server, running `git` with a 2 s bound per command, never taking git's index lock. A repository too large to count untracked files in time is read again without them and says so. The repository's own config applies as for any `git status`; `[agent] git_command`, set in the config file alone, changes the program and the words before each read's arguments (such as `["git", "-c", "core.fsmonitor=false"]`).
- It is read when the zone opens, when each of the agent's tool calls finishes (completed or failed), when a turn ends, when the zone's directory changes, and when the zone gains focus; never on a timer or by watching the file system. The host's terminal server starts at most one read per directory every 5 s, shared by every zone and client watching it; a trigger inside that window brings one trailing read at its end, so the row ends on the latest state.
- Each way it can't be read is shown in the zone: not a repository (no row, taking no height), `git` not installed on the host, git refusing the directory (such as a repository owned by another user), git too slow, and a host whose terminal server can't read git state.
- The terminal server says in its welcome whether it reads git state; Brindle asks only one that does. Two messages are added to client protocol 4 in place, as directory lookups were.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-zones`: an agent zone shows its repository's state in a git row below the breadcrumb row, its details, when it is read, and each state that can't be read; the breadcrumb row's place and the dock's last row account for the git row.
- `terminal-server`: the core says it reads git state; a client can read a directory's git state; the core reads it again as the agent works, spaced per directory; the reads are bounded.

## Impact

- `brindle-remote-protocol`: `GIT_STATUS` (client 79) and `GIT` (core 50), `WELCOME.git`, the shared `GitState` types, transcripts and fuzzing.
- `brindle-remote-agent`: a pure porcelain-v2 parser, probe plan and per-directory read scheduler (`server/core/git.rs`) with fixtures and unit tests; tool-call ends and turn ends from the agent's reducer as read triggers; a bounded git worker on places of its own for child-process workers (`ChildPlaces`, `MAX_CHILD_READS` 2, which `agents-usage-antigravity` shares; `process R8`, whose exception gains the kind, its bounds and the combined worst case); a child-process seam item for running a bounded command and killing its whole tree on each platform (`ports R4`).
- `brindle`: the client's send and answer (`src/server/client`); a pure `GitWatch`, `repo_name` and row model per agent zone (`src/agent/model/git.rs`); the git row's badges and hover card in the dock (`src/agent/view.rs`); the `git` focus stop (`src/pointer_hook.rs`); the dump's `--- git` line.
- `brindle-ui`: `Badge` gains `secondary` (the reference's own variant, for the muted states) and `label_width` (an outline-size badge's width, so the app fits the row without knowing the badge's metrics); the row composes `Badge`, `HoverCard` and the dock column (G35, approved 2026-12-18).
- Config: `[agent] git_command`, a key of the config file alone (default `["git"]`), the program and words the reads run (added by the user 2026-12-19 in place of turning fsmonitor off); README's config reference and `assets/default-config.toml` describe it. No existing key or default changes.
- Docs: `docs/architecture/process-architecture.md` (`process R8`), `docs/code-map.md` (the core's git worker, the dock's git row), `docs/reference/debug-hooks.md` (the `--- git` line, the `git` stop), `remote-protocol/src/client.rs`'s protocol notes, `ui/README.md` (G35 in the gap list), `docs/manual-checks/README.md`.
