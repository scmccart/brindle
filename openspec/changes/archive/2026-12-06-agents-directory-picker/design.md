# Design

## Context

See proposal.md for why. Facts this design rests on, from main at f8a732d (2026-11-30):

- **Where an agent starts today.** `workspace/launch.rs`: `launch_plan` gives `OpenedBy::Window` for every window launch (a shortcut, the new-tab palette, the profile menu, `new_tab`, the window's first tab) and `OpenedBy::AgentCommand(launched_in)` for `brindle agent`; `agent_cwd` takes only a launch's own directory, so "an agent tab never follows the active tab's directory". `agent/spawn.rs`'s `directory` then picks `-d`, the profile's `cwd` (empty ignored), the launch's directory (local only), else the home directory, and on a remote host `None` (the server's home). Terminal tabs instead follow the active zone (`NewTabCwd::FollowActive`).
- **Splits.** `zone_view.rs`'s `split_zone` asks `zone_tree::split_target` for `(host, cwd)`: the split zone's directory when the new zone runs on its endpoint, else none (the profile's, else home). A profile that needs choosing goes to the workspace as `SplitAsk` (the `SplitProfile` palette).
- **A zone's directory** (`ZoneContent::working_directory`): a local terminal's foreground process's (`/proc` on Linux, read on the UI thread when a tab or split asks), the reported one on Windows (checked off the UI thread), a remote terminal's OSC 7 or its host's `PROCESS` report, an agent zone's spawn directory.
- **The core resolves an agent's directory** in the pure `server/platform/piped.rs`'s `agent_dir`: `~` expanded, used when absolute and a directory, **else silently the home directory**. A typo'd `-d` gives an agent in `~` with no word said.
- **Palettes.** `picker.rs`'s `Palette` has a list mode (`brindle_ui::Command`, a case-insensitive subsequence filter on the label, rows keyed by index, `set_groups` with a kept row) and a prompt mode. The conversations palette (`workspace/conversations.rs`, `agent/conversations.rs`) is the precedent for a palette whose rows fill in as a server answers, with a pure model and a dump line. `picker_kill` (ctrl-shift-delete) is the sessions palette's.
- **The core's file searches** (`agents-file-mentions`): `AGENT_FIND_FILES` runs on `finder.rs` worker threads, at most `MAX_SEARCHES` (4), each bounded in time, under `catch_unwind`, `process R8`'s stated exception; `WELCOME.find_files` says the core takes them. Connection-level requests (`LIST`) go through `Connection::ask`, blocking, off the UI thread.
- **Client protocol 4 is unreleased** (v0.3.0, 2026-11-04, shipped 1 to 3), so it is amended in place, as every `agents-*` change has. Client messages use up to 66, the core's up to 46; no open change claims 67 or 47.
- **State.** `session.rs`: `session.toml` in the state directory, `version = 1`, read and written only by the instance holding `session.lock`, written through `StateFile` (ticketed, temporary file and rename); a remote endpoint recorded as a `RemoteTarget` (`RecordedRemote`, `Unread` when it doesn't parse). `Host` compares endpoints by identity (`remote/host.rs`).

## Goals / Non-Goals

**Goals:**
- An agent opened from the window without a `cwd` starts where the user is working, in one keystroke, or anywhere on its host in a few.
- The palette never waits on a host, and a host that can't answer still gives a usable palette.
- A directory the user chose is the one the agent works in, or the zone says why not; never a silent swap for the home directory.
- Recent directories are kept per endpoint, bounded, and never cross hosts.

**Non-Goals:** terminal profiles; creating, renaming or bookmarking directories; a per-profile list; fuzzy matching of folders across the tree; listing across a host's whole tree (one directory per lookup); asking from `brindle agent`; the conversations palette's directory; the Windows hidden attribute; UNC paths (`is_absolute_path` already refuses them as start directories).

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `FIND_DIRS`, `DIRS`, `WELCOME.find_dirs`, `SPAWN_AGENT.cwd_required`, the bounds | wire | `brindle-remote-protocol`, `remote-protocol/src/client.rs` |
| A typed path split into its parent and last part, the match, order and bounds of folder names, the checks, over a directory reader and a clock probe passed in | pure (whole module, new) | `brindle-remote-agent`, `remote-agent/src/server/core/dirs.rs` |
| The core's path style (`PATH_STYLE`: POSIX, or Windows with case-insensitive names) | platform seam (a constant under one name on both platforms) | `remote-agent/src/server/platform/{unix,windows}` |
| A required directory refused rather than swapped | pure | `server/platform/piped.rs`'s `agent_dir` |
| The lookup workers (shared with file searches), the gate, the answer | shell (the core's loop and its workers) | `server/core/finder.rs`, `core/policy.rs`, `core/clients.rs`, `core/agents.rs` |
| `Negotiated.find_dirs`, `Connection::find_dirs` (blocking, off the UI thread), routing `DIRS` | shell (connection threads) | `brindle`, `src/remote/local/connection.rs` |
| When a launch asks (`agent_start`), when a split asks (`split_dir`) | pure (existing whole modules) | `src/workspace/launch.rs`, `src/zone_tree.rs` |
| The recent directories: record, forget, bounds, equality, the file's parse and text | pure (whole module, new) | `src/recent_dirs.rs` |
| The palette's model: rows, checks, the typed path, the next lookup, tab's completion, a choice, the dump line | GPUI-free model (whole module, new) | `src/agent/directory.rs` |
| The palette's shell: opening it, lookups on the background executor, a choice becoming a tab or a split, recording, forgetting | shell (entities) | `src/workspace/directory.rs` (new), `workspace.rs`, `workspace/overlays.rs`, `zone_view.rs` |
| `picker_complete` (tab) and `PaletteEvent::Complete` | shell | `src/picker.rs`, `src/actions.rs` |
| Loading `recent-dirs.toml`, its ticketed writes, the write at quit | shell | `src/main.rs`, `src/session.rs` (`StateFile` takes a file name) |

No crate reference or dependency list changes (`ports R1`, `R3`); `brindle-ui` is unchanged (`ports R2`). The core names no platform type: directory reads are `std::fs` (portable), the style a seam constant (`ports R5`). The three new whole pure modules join fcis's table and `PURE_MODULES` (`fcis R1`–`R3`, `R7`); Windows paths are tested on Linux through `term-core`'s `PathStyle`, never `Path` (`fcis R7`).

## Decisions

### 1. The palette replaces the home-directory default, and nothing else (flagged)

It opens exactly when a window launch would otherwise start an agent in the home directory by default: `launch::agent_start(requested, host, pins, opened, has_tabs) -> AgentStart::{Start(Option<PathBuf>), Ask}` asks only for `OpenedBy::Window`, no usable requested directory, a profile with no non-empty `cwd`, and a window that has a tab. So these never ask: `brindle agent` in any form (`-d`, the launch's directory, `-c`, `-r`, handed off or not), a profile with a `cwd` (`cwd = "~"` is the opt-out that keeps today's behaviour), a restored or attached zone, the window's first tab (there is no tab to go back to, and escape would leave an empty window), a conversation chosen from the conversations palette, and a stopped zone's Continue or New conversation (each carries its directory).

- *Rejected:* asking even with a `cwd` (makes `cwd` pointless); asking from `brindle agent` without `-d` (it already has the shell's directory, and a script can't answer a palette); asking for terminal profiles (they follow the active zone, `tabs`' "Working directory inheritance"); a profile key to turn it off (`cwd = "~"` does that).

### 2. Splits ask only when they have nothing to inherit (open question 1)

`zone_tree::split_dir(split_dir, same_host, profile_pins) -> SplitDir::{In(PathBuf), Default, Ask}`: the split zone's directory on its own host, as `zones` says today; the profile's `cwd`, else `Ask` for an agent profile (another host, or a zone whose directory isn't known, such as `cmd.exe`); `Default` for a terminal. `split_zone` then emits `DirectoryAsk { zone, axis, profile }` as it emits `SplitAsk`, and the zone isn't split until a choice comes back through `split_zone_with`.

### 3. The rows, their order and the highlight

`directory::rows(model) -> Vec<PaletteGroup>`: the active zone's directory (`active zone`) when `same_endpoint`; the host's recent directories (`recent`, or muted `not found`), without the active zone's again; `~` (`home directory`). Labels under this machine's home use `~` (`conversations::shown_dir`); remote ones are shown as recorded. The title is `Directory for <profile>`, with ` on <host>` for a remote one. The first row that can be chosen is highlighted. The model keeps the highlighted directory by value and gives `set_groups` its new index after each refresh (`types R3`), since the list keys rows by place.

### 4. A typed path, its folders, and tab

`directory::typed(query, style) -> Option<TypedPath>`: `~` or `~/…` on any host, else `is_absolute_path` in the host's style (`Host::path_style`; a drive letter on local Windows, `/` elsewhere). While the text is a path, a group first holds the typed row, then the folders the last answer gave, each labelled as the typed text up to its last separator plus the name, so the list's own subsequence filter keeps them while the text grows; a folder equal to the typed path is folded into the typed row. Other text only filters.

One lookup is in flight per palette, the latest text waiting behind it, and an answer echoes its `path`, so an answer for older text never marks newer text (as `agents-file-mentions`' `Mentions`). The previous folders stay while they still match, so the rows don't flicker per key.

Tab is a new action, `picker_complete`, bound to tab in the `Palette` context, raising `PaletteEvent::Complete(ix)`; only the directory palette acts on it, so other palettes keep tab inside as `command-palette` says. On a folder, recent or active row it sets the text to that directory plus the host's separator; on the typed row, to the longest start the listed folders share (`directory::shared_start`, case-insensitive for the Windows style).

- *Rejected:* the prompt mode with its own completion (no rows to choose from); ranking folders fuzzily (paths are typed left to right, and the list already filters); a lookup per key without the latest-behind rule (queues requests over SSH).

### 5. Lookups go to the host's terminal server, for every host (flagged)

The folders and checks come from the core of the profile's endpoint, local included, through a new connection-level request: the agent runs as that core's user, so the core's view is the agent's, and one path serves this machine, SSH and containers, tested by real-role tests. A session-level message can't serve (no session exists yet), and `AGENT_FIND_FILES` walks a session's tree.

- *Rejected:* Brindle listing this machine's folders itself (a second code path, local only, and file-system IO the window would have to keep off its UI thread anyway); listing a whole tree (one directory per lookup is all a typed path needs).

### 6. The wire (`process R4`–`R7`)

| Type | Name | Direction | Payload |
| ---: | --- | --- | --- |
| 67 | `FIND_DIRS` | client → core | `req, check?: [path], complete?: path` |
| 47 | `DIRS` | core → client | `req, checked?: [dir \| null], complete?: {path, dir?, names, partial?}` |
| 32 | `WELCOME` | core → client | `find_dirs?` (new, omitted when false) |
| 15 | `SPAWN_AGENT` | client → core | `cwd_required?` (new, omitted when false) |

- `check`: at most `MAX_DIR_CHECKS` (32) paths; `checked` answers each in order with the absolute directory it names or `null`. `complete`: one path; `dir` is the absolute directory it names, if it is one; `names` the folders of its parent (or of itself when it ends in a separator) starting with its last part, at most `MAX_DIR_NAMES` (50), sorted case-insensitively, links to directories counted (`metadata` follows them), `.` names only when the last part starts with `.`; `partial` when `DIR_ENTRIES` (10,000 entries read) or the shared `SEARCH_TIME` stopped the read. A request with neither field, more than 32 checks, a path over `MAX_DIR_PATH` (4 KiB) or a relative path is refused with `ERROR`; so is an unreadable parent, naming it and why.
- The pure `server/core/dirs.rs` decides all of this over a reader and a clock probe passed in, in `platform::PATH_STYLE` (Windows: `\` and `/`, drive letters, names compared case-insensitively). `~` is the core's own home, the same user's as an agent spawned there.
- **Versions that meet.** All four are additive amendments of the unreleased protocol 4: a client sends `FIND_DIRS` only when `WELCOME.find_dirs` is set (a development core from before it would refuse the unknown type), an older client ignores the new `WELCOME` field, and an older core ignores `cwd_required` and falls back to home as before. Below 4 nothing changes. Number 67 and 47 are the next free in each range.
- **Transcripts** (new fixtures, none edited): `client-find-dirs` (a check and a completion), `client-find-dirs-refused` (a relative path), `client-find-dirs-old-client` (protocol 3's refusal), `client-spawn-agent-cwd-required` (the refusal naming the directory). Both decoders are fuzzed, and the largest `DIRS` is asserted to fit one frame.

### 7. Workers: `process R8`'s exception widened

Lookups run on `finder.rs`'s workers and share its `MAX_SEARCHES` (4) and `SEARCH_TIME` (250 ms) with file searches, under `catch_unwind`; a fifth is refused with `ERROR`. R8's stated exception is reworded to name "a client's file search of an agent session's directory, or a directory lookup" and keeps its end condition. No other rule needs an exception.

### 8. A chosen directory is required (flagged; open question 4)

A palette choice spawns with `cwd_required`. `agent_dir` takes `Fallback::{Home, Refuse}` and returns `Result<PathBuf, DirRefusal>`; with `Refuse`, a path that isn't an absolute directory there is refused, and the core answers the `SPAWN_AGENT` with `ERROR` saying `<dir> isn't a directory`, starting nothing. The zone shows it as any start the server refused (`agent-zones`' agent that can't be started), its text naming the directory and `Host::name()` (`railway R6`). `brindle agent -d` keeps the home fallback, unchanged by this change.

- *Rejected:* the silent fallback for a choice (the failure would be hidden); Brindle comparing the requested and the reported directory afterwards (`~`, links and case make that unreliable).

### 9. Recent directories: what is recorded, and where it lives in memory

`RecentDirs` (pure, `src/recent_dirs.rs`): one list per `Host` (identity equality, so profiles that differ only in `attachments_dir` share one), hosts most recently used first. `record(host, dir, style)` puts `dir` first and removes an equal one (equal: the same text once a trailing separator is trimmed, case-insensitive in the Windows style), keeping `MAX_DIRS` (20) per host and `MAX_HOSTS` (16); `forget(host, dir)`; `for_host(host)`. A GPUI global holds it, with the file it saves to.

The window records the directory Brindle asked for whenever it opens an agent zone with a new session in a known directory: a tab or split (palette, profile `cwd`, inherited), `brindle agent` (its `-d` or launch directory), a conversation opened into a new zone, New conversation. A start in the home directory by default, a restore and an attach record nothing; the home row is always offered anyway. It records at the start, not when the agent is ready: the directory is the user's choice, whatever the agent then does. A directory that isn't UTF-8 isn't recorded (TOML holds text), logged once at `debug`. One list per host, shared by every agent profile there (open question 2).

### 10. The state file (`process R15`)

```toml
version = 1

[[hosts]]
dirs = ["/home/u/src/api", "/home/u/notes"]

[[hosts]]
remote = { type = "ssh", host = "A8" }
dirs = ["/srv/app"]
```

- `recent-dirs.toml` beside `session.toml`, so it follows `BRINDLE_STATE_DIR`, the elevated directory on Windows and "One process owns the state": `main` reads it once it holds `session.lock`, and only that instance writes it. A debug run beside an instance neither reads nor writes it; a separate file because the list must outlive "nothing open", which empties `session.toml`, and survive `--no-restore`.
- Written through `StateFile` (given the file name), off the UI thread, at most once per 2 s after a change, and again in `Workspace::quit`'s path (`process R16`).
- Read with `recent_dirs::parse(text) -> RecentLoad::{Read(RecentDirs), Bad(String), Newer(u32)}`: `Bad` is logged and replaced by the next write; `Newer` is logged and neither read nor written for the run (`Writable::No`), so a downgrade never erases a newer build's file. A host whose `remote` doesn't parse is left out (as `RecordedRemote::Unread`), the rest kept. Within version 1 only optional keys are added and unknown keys are ignored; anything else is version 2.

### 11. The model's types (`types R1`, `R2`)

`AgentStart::{Start, Ask}`; `SplitDir::{In, Default, Ask}`; `DirThen::{Tab { profile: ProfileKey }, Split { tab, zone, axis, profile: ProfileKey }}`; `Row::{Active(dir), Recent { dir, check }, Home, Typed, Folder(dir)}`; `Check::{Unchecked, Checking, There(PathBuf), Missing, Failed(String)}`; `TypedState::{Checking, Dir(PathBuf), Missing, Unchecked(String), Refused(String)}`; `Lookups::{Offered, NotOffered, Unreachable(String)}`; `DirChoice::{In(PathBuf), Home}`; `RecentLoad` above.

What they rule out: no half-made tab or split exists while the palette asks (the launch is a `DirThen` value, and escape drops it); a `Missing` or `Refused` row is disabled and a choice is the model's row, not an index alone, so it can't be chosen; an answer is matched to the text it echoes, so a stale one can't mark newer text; `Home` carries no path, so it is sent as no directory, as today.

### 12. Failures (`railway R6`, `R8`)

| Failure | Shown |
| --- | --- |
| The host can't be reached, or its core lacks `find_dirs` | the palette's rows unchecked and choosable; a typed row alone, its detail `not checked: <why>` (`Lookups::Unreachable`, `NotOffered`) |
| A lookup refused (a relative path, too many at once, an unreadable folder) | the typed row's detail gives the reason; recent rows stay unchecked |
| A recent directory gone | its row muted `not found`, kept until forgotten or pushed past the bound |
| The chosen directory gone at the start | the zone's start failure naming the directory and host (decision 8) |
| `recent-dirs.toml` bad or newer | a log line; the palette lists no recent directory |
| A write of `recent-dirs.toml` fails | a log line, once per cause; the list stays in memory |

Nothing about the palette goes on the window's notice line: each failure is shown on the row or zone it belongs to.

### 13. Restarts, crashes and upgrades (`process R1`–`R3`, `R12`)

The server keeps nothing: a lookup in flight when the core restarts or is upgraded is lost with its connection (a worker that ends after its core just ends), and the palette marks its rows unchecked until the next text change asks again. `cwd_required` lives only in the spawn: a running session is unaffected, and a core that adopts it after a restart has nothing to keep. The holder is untouched (`process R1`). A Brindle crash loses at most the last 2 s of recorded directories; the worker's answer is dropped with the connection. An upgraded remote helper takes lookups from its first `WELCOME`.

### 14. The dump (`testing R2`)

`--- palette directory profile="…"[ host="…"] lookups=offered|not-offered|unreachable typed=none|checking|dir|missing|unchecked|refused[ partial]`, then the palette list line and its rows (`label  detail`), as `command-line`'s new requirement says. CLAUDE.md's dump paragraph gains it.

### 15. Tests

- **Unit:** `launch::agent_start` over hosts, pins, openers and an empty window; `zone_tree::split_dir`; `recent_dirs` (record, repeats, the trailing separator, Windows case, both bounds, forget, hosts apart by identity, `parse` of v1, bad, newer, an unreadable remote, the text round trip); `directory` (rows and order, the active zone on another host, labels with `~`, typed paths per style with Windows paths on Linux, folders folded and labelled, the latest-behind rule, an older answer ignored, `shared_start`, the highlight kept by value, every `Lookups` and `Check`, the dump line); `server/core/dirs.rs` over a tree in memory (the split, `~`, links, `.` names, sorting, case on the Windows style, each bound with `partial`, each refusal); `agent_dir` with `Refuse`.
- **Protocol:** the four transcripts, fuzzing, the frame bound.
- **Real roles** (`remote-agent/tests/`): a lookup's checks and completion on a temporary tree; a relative path and a fifth at once refused; `WELCOME.find_dirs` on 4 only; a required missing directory refused and nothing spawned, a required present one given to `session/new`.
- **E2E:** `agent-directory-palette` (a Shell in a case directory, the agent profile's shortcut: the dump's palette with the shell's directory first; enter: the fake agent's `session/new` `cwd`; a second run with `--no-restore` lists it as recent); `agent-directory-typed` (typing a path, its folders, `--key tab`, `list_confirm`, and a missing path disabled); `agent-directory-escape` (no tab, focus back); `agent-directory-recent-gone` (a seeded `recent-dirs.toml` with a removed directory: `not found`, then `picker_kill` forgets it, the file rewritten); `agent-directory-cli` (`brindle agent Fake` and `-d` open no palette); `remote-agent-directory` (the SSH fixture: the remote's folders, the local directory absent, the agent in the chosen one); `windows-agent-directory` (a drive-letter path and its folders). Existing cases that open an agent profile from the window without a `cwd` get one.
- **Manual:** a pointer press on a row; the muted row's legibility in brindle-light, brindle-dark and solarized-dark; a real agent over SSH started in a chosen directory.

### 16. The zone shows its directory (user feedback, 2026-12-06)

The user wanted the working directory on screen, simple for now, mostly to help with testing. Once a palette chooses it, it matters even more. The zone already resolves the directory at spawn (`spawn::directory`), and a continued or attached session gets it from its session record. A pure `directory_label(path, home, host) -> Label` gives the text. The home directory becomes `~`. A path longer than 40 characters keeps its last two components after `…/`. A remote host is named first (`A8:~/src/api`). The full path goes in the tooltip.

The label is an `InputGroupText` (shadcn Input Group's text addon, muted) at the end of the prompt input's `block-end` addon, before the Context trigger. It shows in every phase, starting included, so it is there when a start fails in the wrong directory. The dump's `--- agent` line gains `cwd="…"`, the full path.

*Rejected:* the zone header. It shows only when the tab has two or more zones. *Rejected:* the tab title. The session title owns it (`agents-session-title`). *Deferred:* a press that opens the directory palette to start over somewhere else. Comes with a "change directory" action, if the user wants one.

## Risks / Trade-offs

- [One more step before every agent tab without a `cwd`] → enter takes the active zone's directory, and `cwd = "~"` restores the old default.
- [A lookup per typed change over SSH] → one in flight per palette, the latest behind it, the old folders kept while they match.
- [The first row reads `/proc` on the UI thread on Linux] → it is the call new terminal tabs and splits already make (`ZoneContent::working_directory`); moving it off the thread is outside this change.
- [`~/x` and `/home/u/x` recorded as two entries] → most entries come from absolute directories (palette choices are the core's `dir`; splits and launches are absolute); a remote profile's `cwd = "~/x"` stays as written.
- [Folders hidden only by the Windows attribute are listed] → harmless for a directory to start in; a non-goal.
- [An older remote core silently starts in home despite a choice] → only until the helper is upgraded, which the first newer Brindle does.

## Migration Plan

Nothing to migrate: there is no recent-directories file before this change, and a missing one is an empty list. Users who want the old behaviour set `cwd = "~"`. Rolling back leaves `recent-dirs.toml` unread.

## Open Questions

1. **Splits on the same host** (decision 2): keep inheriting the split zone's directory without asking (recommended: a split means "beside this", and `zones` makes it a deliberate rule), or ask every time with that directory first and highlighted?
2. **One list per host or per profile** (decision 9): shared by every agent profile on a host (recommended: the user's projects are the same whichever agent works in them), or one list per profile?
3. **Which starts record** (decision 9): every agent zone the user opens, `brindle agent` and profile `cwd`s included (recommended), or only palette choices?
4. **`brindle agent -d` to a missing directory** (decision 8): keep today's silent home fallback (recommended for this change, to keep it to the palette), or make `-d` required too, as a follow-up?
