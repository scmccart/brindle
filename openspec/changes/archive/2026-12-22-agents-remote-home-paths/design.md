## Context

What the code does today:

- `DirectoryModel::confirm` (`src/directory_palette.rs`) gives a listed folder as its row is written (`~/src/garden`), but a typed path or a checked recent row as the host answered it (`/home/u/src/garden`).
- `Agent::zone_dir` (`src/agent/mod.rs`) prefers the directory the zone was started in over the conversation's `cwd`. `git_trigger` sends it in `GIT_STATUS`.
- `check_dir` (`remote-agent/src/server/core/git.rs`) refuses a path that isn't absolute; the answer becomes `GitState::Refused`, drawn as `git error`.
- `GitWatch::answered` drops an answer whose directory isn't the string it asked for, and the core pushes after a tool call or a turn under the session's absolute `cwd`. So a zone watching `~/…` would miss pushes even if the core expanded the path.
- The app only knows this machine's home, so a remote's `/home/u/…` is never shortened (`Agent::dir_shown`, `crumb_root_of`, `Opening::home`).

The cause of the reported garden error is read from the code. It hasn't been reproduced against A8; task 2.1 pins it with a failing test first.

## Goals / Non-Goals

**Goals:**
- No `git error` for a directory written with `~`, with servers old and new.
- One spelling shown per directory: `~` where it is under the host's home, whoever wrote it.

**Non-Goals:**
- Terminal tab titles and shells' own directories (OSC 7), and the file mention list, which is relative to the zone.
- Finding the home of a host Brindle isn't connected to. No connection is opened to learn it.
- Links and file paths inside a conversation.

## Decisions

### 1. The client chooses the full path to ask git about

A pure `git_dir(zone: Option<&str>, conversation: Option<&str>, home: Option<&str>, style) -> Option<String>` in `src/agent/model/git.rs`:

| Zone's directory | Answer |
| --- | --- |
| a full path | it, in its normal form |
| `~` or `~/…`, none, or no full path on that host (`/c/src` or `C:src` on Windows) | the conversation's `cwd` |
| `~` or `~/…`, no conversation yet, home stated | expanded |
| none of these known | `None`: nothing is asked |

On Windows a path on a share or another device (`\\server\share\…`, `\\wsl.localhost\…`, `\\?\…`) is a full one here, though `is_absolute_path` takes only a drive's. An agent works in one, and dropping it lost a row that showed before: the core refuses the ask, which the row says, and pushes the state after the agent's work. A Git Bash or WSL path isn't one: the core starts such an agent at home, so the conversation's directory is the true one.

The conversation comes before the expansion because the core starts an agent by the `HOME` of the environment the agent gets (the profile's `env` over the relay's or the login shell's), and `WELCOME.home` is the core's own. They are usually one, and when they aren't only the conversation says where the agent is. For the same reason the home here is the one the zone's own connection stated, never one remembered from an earlier connection. The breadcrumb's tooltip is the same path (`Agent::full_dir`).

`git_trigger` and `git_follow_dir` both use it, so the ask goes out when the conversation starts and its `cwd` arrives. `git_follow_dir` already runs on every update; learning the home is one more call to it. The watch is then keyed by the same string the core pushes under.

*Alternative: `check_dir` expands `~` in the core.* It needs every host upgraded, and the answer still wouldn't match what the zone asked for. The core's rule (absolute only) stays.

### 2. `WELCOME.home`

`Welcome` gains `home: Option<String>` (`#[serde(default, skip_serializing_if = "Option::is_none")]`), filled from `platform::files::home_directory()`, the function the finder already expands `~` with, in `normal_dir`'s form, on connections that negotiated 4 only, as `find_dirs` and `git` are. It is additive (`process R4`–`R6`).

| | New client | Old client |
| --- | --- | --- |
| **New core** | home known | ignores the field |
| **Old core** | `None`: decision 5 | as today |

The client parses it at the boundary into `Option<HostHome>`, a private-field type whose constructor takes the path style and refuses a path that isn't absolute, is over `MAX_DIR_PATH`, or has a control character, which would act on the text the tooltip draws around it (`types R5`); refused is `None`, logged once, never a failed connection.

It is sent on every connection and stored nowhere: a core restart, an upgrade, or a Brindle crash loses nothing. The relay reads only the `WELCOME` fields it needs (pid and build), so it needs no change. If home changes on the host (a different `HOME` on the next core), the next connection says so.

*Alternative: a field on `DIRS`.* Only the palette would learn it, and a restored zone never opens the palette. *Alternative: take it from a `~` lookup's expanded answer.* Works with old servers, but costs a request per host and a second source of the same fact.

### 3. Who holds it

`Negotiated` (`src/server/client/connection.rs`) keeps it, and `home()` is forwarded beside `offers_*`. A lookup already runs on the connection off the UI thread, so its result carries the home back to the palette's model. An agent zone gets it with `SessionRunning`. For the local host the core's answer isn't needed: `dirs::home_dir()` stays, so nothing changes before the first connection.

The last home said by each endpoint is kept in memory for the window's process, so a second palette for `A8` shows `~` at once. An endpoint here is a remote's name and its keys: a zone opened before `[remotes.A8]` was edited stays on the machine it is on, with that machine's home. It isn't written to disk: a stale home on disk would shorten wrongly with nothing to correct it until a connection.

### 4. Paths are kept as written, compared in full, and shown short

With the home known, `expand(dir, home, style)` and `shown(dir, home, style)` in `src/directory_palette.rs` are each other's inverse, both pure:

- **Kept** (a zone's directory, recents, the saved session, what a start or a list asks for): as the person picked or typed it, in the host's normal form.
- **Compared** (`same_dir` for recents, the palette's rows, `lister_plan`): the full path.
- **Shown** (rows, breadcrumb, titles, reasons, Tab's completion): `~`.

`~` is display and comparison only. An earlier draft kept full paths, which wrote a home into the directory that the next agent, split, chooser, or conversation started in. That home may not be the agent's (decision 1), or may be a remembered one gone stale (decision 3), and the zone then moved for good without a word. So on a remote a typed `~/src`, a folder listed under it, and a recent written `~/src` each confirm as `~/src`, whatever the host answered, and the core expands it at every start as it did at the first. A path written in full confirms as the host spells it. On this machine `~` is Brindle's own home and is expanded as the zone starts, as everywhere else in the app.

The exception is a conversation continued in a new session. ACP ties it to its directory's full path, and the core hands the agent the path it is sent, `~` included (only a new conversation's is expanded). So a conversation from another zone's list is continued in that zone's `Agent::full_dir`, which is its conversation's directory, as a stopped zone's own is already continued in the conversation's `cwd`.

A recent `~/src` and `/home/u/src` compare equal once the home is known, and choosing either keeps it as it was written, in place of both. No migration: `RecentStore` keeps reading both. The checks a lookup made are kept by the text they asked, so a stale home never marks another row.

`shown` uses `dir_within` for the host's style: `/home/user2` isn't under `/home/u`, and on Windows the comparison ignores case and the remainder keeps `\`. `~` alone is the home itself. The confirm still goes through the check, so a folder gone since is refused as today.

### 5. The home isn't known

Before the first connection, or with an older core, `home` is `None` and:

- absolute paths show in full;
- decision 1 still gives git a full path from the conversation.

When the home arrives with the palette open, the model re-derives its rows; the highlight follows the row's directory, not its index (`types R3`), and typed text isn't touched. Enter then does what it would have done before:

- **The palette filters by a row's label**, so a label that changes can drop its row and leave another highlighted. While the text is a full path every row lists its full path, folders and home included; for any other text (`~…`, a plain word, none) each lists from home. The rows read like the text, on this machine too, where a typed full path used to hide every directory under home. (Taken from the review's recommendation, 2026-12-22, over matching both forms, which needs a search text on `brindle-ui`'s Command item.)
- **A plain word can match only the full form** (`home` in `/home/u/src`), as can a `~` form made by a stale home. Following the home would then drop the highlighted row, so the model holds it (`later_home`) and the rows stay as they read until the text changes.
- **Two rows can become one.** The row left is written as the highlighted one was (`picked`), so a highlighted `/home/u/src` folded into a recent `~/src` still starts in `/home/u/src`.

### 6. Windows hosts

A Windows host is this machine only (remotes are Linux). Its core reports `C:\Users\u`; the app uses its own answer, so the field changes nothing visible there. Tests cover the Windows style through the pure functions on every platform.

### 7. Layers and failures

| Piece | Layer |
| --- | --- |
| `git_dir`, `expand`, `shown`, `HostHome` parsing, row derivation | pure (`fcis R1`–`R3`) |
| `Welcome.home` | `remote-protocol` |
| Filling it | core shell, through the existing platform item (`ports R5`) |
| Keeping and forwarding it | `src/server/client`, no envelope past it (`types R9`) |

There is no new failure to show: an unknown home is the old display. A git read that fails for another reason still says `git error` with its reason.

### 8. A typed directory is highlighted over the rows it matches

The Command highlights the first match on each change of its text, among the rows it had before the change, and the palette kept that row by its directory. With `~/src/api` recent, typing `~/src` therefore left `~/src/api` highlighted, and enter started there. Listing full paths under a typed full path (decision 5) made that so for `/home/u/src` too.

`DirectoryModel::highlight_after` (pure) decides instead, from the row that was highlighted and the text before the change:

- The text changed to one that names a directory (`typed`: `~…`, or a full path in the host's style): the typed row, first in the list. Its lookup doesn't matter: checking, found, missing, or refused. On a missing one enter does nothing, which is what the row says.
- Anything else (a plain word, an answer, the home learned, a row forgotten): the highlighted row, kept by its directory as before. A row the person moved to thus stays until they type again.

The typed row's own label is the text, so no filter and no home learned can drop it. Home typed as `~`, or in full on this machine, chooses `DirChoice::Home`, since enter now lands on the typed row there and home isn't recorded as recent. A remote's home typed in full stays as typed (decision 4).

*Alternative: highlight the first match on every change.* The typed row is first, so it would do the same for paths, but it would also change which row a plain word highlights when the rows change with it.

## Design system

No new component; the text in existing ones changes.

| Part | Follows | Difference |
| --- | --- | --- |
| Directory palette rows | Command, https://ui.shadcn.com/docs/components/command | none new |
| Zone breadcrumb and its tooltip | Breadcrumb, https://ui.shadcn.com/docs/components/breadcrumb; Tooltip, https://ui.shadcn.com/docs/components/tooltip | none new |

## Risks / Trade-offs

- [The agent's `cwd` may be a symlink's target while the zone was opened through the link] → git is asked about the zone's own path when it is absolute, as today. For a `~` directory it is asked about the conversation's, which is the string the core pushes under.
- [The palette checks a `~` path by the core's `HOME`, and the agent starts by its own] → when they differ, a directory marked `directory` may not be there for the agent, which then refuses to start and says so (a chosen directory is required), or is the agent's own `~/…`, which is what was typed.
- [A recent directory written in full doesn't follow a home that moves, and reads `not found` afterwards] → one written with `~` follows it. Brindle can't tell a moved home from another directory, so it rewrites neither.
- [`agents-breadcrumb-menus` changes the same breadcrumb] → this change touches only the directory's text and tooltip. Land this one first.
- [A remote shows full paths until its helper is upgraded] → stated in the README. Brindle copies its helper to the host, and the field is there once a core of that build runs.

## Migration Plan

One PR. No state or config migration. Rolling back leaves recents in either form, which older builds read.

## Questions for the user (answered)

**The recommendation was taken without asking (2026-12-22):** (a), the full path in the tooltip.

1. **What should the breadcrumb's tooltip show for a directory under a remote's home?**
   - a. The full path, `/home/u/src/garden` (recommended: it is the one place left to see or check it).
   - b. The same `~` form as the crumb.

The specs follow (a).
