# Design

## Context

See proposal.md, "Why", for the run that missed and the four comparisons that disagree. What shapes the approach:

- **`PathStyle` already lives in `brindle-term-core`** (`term-core/src/shell_integration.rs`), with `is_absolute_path`, the one rule for what a program's path may name. Both binaries depend on the crate (`ports R1`), and it must stay pure (`fcis R4`).
- **The app knows a host's style; the helper doesn't yet.** The app has `LOCAL_PATH_STYLE` (`src/terminal/process.rs`, its seam) and `Host::path_style`, which is POSIX for every remote endpoint (Linux only). The helper names no `PathStyle` today: its seams turn a requested directory into a `PathBuf` (`server/platform/piped.rs`, `agent_dir`, through `agent_directory` and `required_directory` on each platform) and back to text with `to_string_lossy`, so `C:/x` reaches the agent as `C:/x`.
- **The core decides the agent's directory.** `client_spawn_agent` (`remote-agent/src/server/core/agents.rs`) takes a continued conversation's `cwd` as sent, and otherwise resolves `SPAWN_AGENT`'s `cwd` through the seam. That text becomes the `AgentSession`'s `cwd`, the session's listed `cwd`, every `session/*` request's `cwd`, and the transcript's `Conversation.cwd`.
- **`agents-clear-rename` (PR #238)** changes the list filter's `same_dir` to fold `/` and `\`, case, and the `/C:/…` form whenever the text starts with a drive letter, on any host, and pins it with Antigravity 1.5.27's captured list (`a_windows_directory_matches_its_conversations_however_written`). It fixes the filter for the run that missed; it doesn't touch the app's comparisons or what the agent is given.
- **`Path` can't read a Windows path on Linux** (`docs/reference/windows.md`, pitfalls). `src/agent/conversations.rs` uses `Path::strip_prefix` and `to_string_lossy` for its comparison and its `~` display, so it is wrong for a Windows path in a Linux test and ignores case on Windows.

## Goals / Non-Goals

**Goals:**

- One pure normal form and one comparison, in `brindle-term-core`, used by the helper's list filter and the app's lister choice, recent directories and directory palette.
- The agent is given the normal form by the core, whichever build the client is.
- What an agent zone keeps and shows is the normal form.

**Non-Goals:**

- Reading a file system to decide whether two paths are one place: no `canonicalize`, no symbolic link resolution, no UNC-to-drive mapping.
- A terminal tab's directory: where a terminal starts, what a shell reports (OSC 7, 9;9, 633) and what a restored terminal tab keeps are unchanged. A terminal's directory is normalized only where an agent takes it up.
- A relative `-d`. Its meaning (the core's home fallback) is unchanged.
- Telling the client the directory the core resolved (a remote profile's `~/src` still shows as `~/src`).

## Decisions

### 1. The normal form

`normal_dir(path, style) -> String`, in a new module `term-core/src/directory.rs`, beside `shell_integration`'s `PathStyle`:

| | Windows | POSIX |
| --- | --- | --- |
| Accepted absolute input | `X:\…` or `X:/…` (`is_absolute_path`), `/X:/…` (OSC 7's and Antigravity's URL path), `\\?\X:\…` (`canonicalize`'s verbatim form) | `/…` |
| Separators | every `/` becomes `\`; repeated ones collapse | repeated `/` collapse |
| Drive letter | upper case | n/a |
| `.` | dropped | dropped |
| `..` | removes the name before it, never past the drive root | kept as written |
| Trailing separator | dropped, except the root `X:\` | dropped, except the root `/` |
| Case of names | kept as written | kept as written |
| Any other text (`~`, `~/src`, relative, UNC, device paths) | unchanged but for a trailing separator | unchanged but for a trailing separator |

Each style follows its own platform's rule for `..`: Win32 resolves it lexically (`GetFullPathNameW`) before the file system sees the path, so `C:\a\link\..` is `C:\a` on Windows whatever `link` is; Linux resolves it in the file system, so `/a/link/..` is the parent of `link`'s target and is left alone. Names keep their case, so the zone shows what the person typed after the drive.

`~` stays as written because the core expands it (`expand_home` reads `~/`), and a remote profile's `~` is the endpoint's to expand. UNC and device paths pass through because Brindle doesn't treat them as plain directories (`is_absolute_path`), and because folding `//host/share` into `\\host\share` would invent a share (`reported_dir`'s rule).

**Alternatives.** `std::fs::canonicalize` or `dunce`: reads the disk (a remote host's from the app), resolves links the person chose to keep, and fails for a directory that is gone, which the palette must still show (`agents-directory-picker`). `Path::components`: splits on `/` only on Linux, so a Windows path can't be tested there (`fcis R7`).

The normal form is infallible and returns text: whether a directory may be used is `is_absolute_path`'s and the core's question (`railway R7`), not this one's.

### 2. One comparison

`same_dir(a, b, style) -> bool`: the two normal forms are equal, compared without case in the Windows style (`char::to_lowercase` on each, as `recent_dirs.rs` and `directory.rs` fold today). A third helper, `dir_within(dir, base, style) -> Option<String>`, gives the rest of `dir` below `base` (in the normal form, `\` or `/` by style), for the `~` display in `src/agent/directory.rs` and `src/agent/conversations.rs`.

**Alternatives.** ASCII-only folding, as `agents-clear-rename`'s filter does: NTFS also folds non-ASCII names, and two of today's three Windows comparisons already use Unicode lower case. NTFS's own upcase table: exact, but a table Brindle would carry and keep current; Open Questions.

### 3. The host's style decides, not the text's shape

The app passes `host.path_style(LOCAL_PATH_STYLE)`, as it does today. The helper gains `PATH_STYLE: PathStyle` in each platform's `piped.rs` seam (`server/platform/unix/piped.rs` POSIX, `server/platform/windows/piped.rs` Windows; one item name on both, `ports R4`, `R5`), and passes it to the pure code.

**Alternative.** Reading the style from the text, as `agents-clear-rename`'s filter does (a drive letter, or `/` and a drive letter, means Windows). `/C:/x` is an ordinary Linux directory, so on a Linux host that filter folds its case and separators; and the shape says nothing about a POSIX path's case. The host knows its style, so the text needn't guess.

### 4. Both the core and the app normalize

- **The core (what the agent is given).** `agent_dir` (pure, `server/platform/piped.rs`) takes the style and returns the normal form of the directory it chose; `agent_directory` and `required_directory` pass `PATH_STYLE` through and stay thin (`ports R7`). `client_spawn_agent` writes a continued conversation's `cwd` in the normal form before it queues the spawn, so the session, its listing, `session/load` and `session/resume`, and the transcript's `Conversation.cwd` all hold one text. A client of an older build, which sends `C:/x`, gets the fix from a new core.
- **The app (what a zone keeps, shows and compares).** `spawn::directory`'s result is written in the normal form for the host (covering `-d`, a profile's `cwd`, the pane's directory a split or list inherits, and `brindle agent`'s directory), as is `spawn::continuing`'s conversation directory and the directory palette's `DirChoice::In`. A new app with an older core still shows and compares one form, and gives the older core a normalized `cwd`.

This answers the proposal's first question: both. **Alternatives.** The core alone: the zone's breadcrumb and the lister choice read the app's own text, so `C:/x` would still show, and a zone in `C:/x` wouldn't answer a list for `C:\x`. The app alone: an older client still hands the agent its spelling. The comparison alone (no normal form): every reader stays right, but the agent records whatever spelling came in, and the zone shows it.

### 5. The list filter takes the session's style

`AgentSession` (`remote-agent/src/acp/reduce/mod.rs`) gains `style: PathStyle`, given by its constructor; `page(listing, cwd, style)` keeps a conversation when `same_dir(listed.cwd, cwd, style)`. The core builds sessions with `platform::PATH_STYLE` (`server/core/sessions.rs`, and `acp/checkpoint/adopt.rs` through its caller). The style is not checkpointed: it is the host's, and a core that adopts a session runs on the same host. `agents-clear-rename`'s `same_dir` is removed; its capture test stays, run with `PathStyle::Windows`, with its `/home/U` assertion kept and a `/C:/x` against `/c:/x` assertion in the POSIX style added.

**Alternative.** Passing the style with each `Input::List`: every list call site carries a constant the session can hold once.

### 6. The recent list converges without a migration

`RecentDirs::record` and `forget` store and compare the normal form. `RecentDirs::parse` takes this machine's style (`LOCAL_PATH_STYLE`, from the shell in `main.rs`), and writes each local entry in the normal form as it reads it, keeping the first of two that are one; remote entries are POSIX. Its guess (`Host::Local` is Windows when an entry holds `\`) goes. The file's format and `VERSION` are unchanged: the entries are still strings, so an older build reads a file this one wrote (`process R15`).

### 7. Old spellings are matched, not rewritten

A conversation an agent recorded under `C:/x`, a transcript `Conversation.cwd` from an earlier core, and a checkpointed session's `cwd` keep their text. The comparison matches them (the proposal's third question: comparison alone, no migration). The core doesn't rewrite an adopted session's `cwd`, because its agent runs with that text and a `session/load` of it must name what the agent was given.

### 8. A share and a drive stay apart

`\\server\share\x` and `Z:\x` mapped to it are two directories to Brindle (the proposal's fourth question). Telling them apart needs the mapping, which is per logon session and on the host's disk.

### Layers and crates

| Part | Layer | Crate and file |
| --- | --- | --- |
| `normal_dir`, `same_dir`, `dir_within` | pure | `brindle-term-core`, `term-core/src/directory.rs` |
| `agent_dir` with a style | pure | helper, `server/platform/piped.rs` (ungated, tested on Linux) |
| `PATH_STYLE` | platform seam | helper, `server/platform/{unix,windows}/piped.rs` |
| `client_spawn_agent`'s continued `cwd` | shell (loop handler) applying the pure function | helper, `server/core/agents.rs` |
| `page` and `AgentSession::style` | pure (reducer) | helper, `acp/reduce/list.rs`, `acp/reduce/mod.rs` |
| `spawn::directory`, `continuing` | pure | app, `src/agent/spawn.rs` |
| `same_dir` with a style, `shown_dir` | pure | app, `src/agent/conversations.rs` |
| `same`, `trimmed`, `shown` | pure model | app, `src/agent/directory.rs` |
| `RecentDirs` | pure model | app, `src/recent_dirs.rs`; read in `main.rs` (shell) |

No crate gains a dependency, and no reference changes direction. No view, thread or seam decides anything new (`fcis R1`, `ports R6`, `R7`).

### Types

`PathStyle` stays the closed two-variant enum it is; every new `match` on it names both (`types R2`). No new outcome type: the normal form can't fail, and nothing it doesn't accept is refused here. A `NormalDir` newtype was considered (`types R6`, `R11`): the directory crosses the wire, the transcript, TOML and `PathBuf` as text, so it would be unwrapped at each of those, and `same_dir` normalizes both sides itself, so no reader relies on an invariant a type would carry (`types R12`).

### Wire, state and versions

No message, field, config key or file format changes. `SPAWN_AGENT`, `SESSIONS` and the transcript carry the same `String` fields with another spelling in them, so every client and core version pair meets as before (`process R4`, `R5`), and the existing transcript tests stay byte for byte (`process R6`). Within the core:

- **Core restart.** Adopted sessions keep their checkpointed `cwd`; their style comes from the new core's seam, on the same host.
- **Brindle crash.** Nothing in the core changes; the app reads `recent-dirs.toml` and normalizes it as above.
- **Upgrade.** A new core adopting an old core's session keeps its `cwd` text, and lists through the comparison, so the session's earlier conversations are still found. An older core given a normalized `cwd` by a new app works as before.

### Rules relied on

`fcis R1`, `R3`, `R4`, `R6`, `R7`, `R8`; `ports R1`, `R4`, `R5`, `R7`; `types R2`, `R12`; `railway R5` (the normal form never panics on any text, including non-UTF-8-boundary slicing); `process R4`–`R6`, `R15`; `testing R1`, `R13`, `R16`, `R17`. No exception is needed.

### Tests, by layer (`testing R1`)

- **Unit, `term-core/src/directory.rs`:** a table per style for the normal form (each row of decision 1, `..` past the root, `\\?\`, `/C:/`, UNC, `~`, empty text, non-ASCII names) and for `same_dir` and `dir_within`.
- **Unit, helper:** `agent_dir` in the Windows style on Linux (`server/platform/piped.rs`); `page` with mixed spellings in both styles, and the Antigravity capture (`acp/reduce/list.rs`).
- **Real process, `remote-agent/tests/agents.rs`:** a fake agent records `session/new`'s and `session/list`'s `cwd` for a spawn asked in a non-normal spelling, and lists conversations under another; the test pairs Linux (`/./`, a trailing `/`) and Windows (`c:/…`) spellings, so each platform's CI checks its own (`testing R17`).
- **Unit, app:** `spawn.rs`, `conversations.rs` (`lister_plan` and `shown_dir` with Windows paths on Linux), `directory.rs`, `recent_dirs.rs` (record, forget, and parse of an old file with both spellings).
- **Workspace test,** `src/workspace/window_tests/agents.rs`: a zone started in `<dir>/./` answers a list from a shell in `<dir>`, and its label shows `<dir>`.
- **No e2e case.** `-d` parsing is unit-tested, and every step after it is covered above; the agent-zone journey already has its e2e case (`testing R19`). A real Claude on Windows can't run in CI, so the run that missed becomes a manual check (`testing R16`), handed to the Windows peer.

### Design system

Only the text in existing parts changes.

| Part | Follows (pinned reference, `ui/README.md`) | Differences |
| --- | --- | --- |
| The zone's directory crumb and its tooltip | shadcn `Breadcrumb`, `BreadcrumbPage` (https://ui.shadcn.com/docs/components/breadcrumb) | None: its text |
| The conversations palette's title and "no earlier conversation" message | shadcn `Command` (https://ui.shadcn.com/docs/components/command) | None: its text |
| The directory palette's recent rows | shadcn `Command` item (https://ui.shadcn.com/docs/components/command) | None: its text, and one row where two were |

## Risks / Trade-offs

- [An agent keys a conversation by the exact `cwd` text it was given, so `session/load` with `C:\x` misses one recorded under `C:/x`] → `session/load` and `session/resume` name the conversation by id; that no agent also checks the `cwd` text is inferred, not observed. The manual check continues, on Windows, a conversation an earlier build started with `-d C:/…`, and a failure there shows as the zone's existing "can't continue" state, not a lost conversation.
- [An adopted session from an older core keeps `C:/x`, so its zone's label (which reads the app's text) and the agent's text differ until the next start] → Shown only for sessions started before the upgrade; lists still match.
- [Unicode lower case and NTFS's upcase table disagree for a few characters] → Two such directories would be listed apart, as today; Open Questions.
- [`..` resolved on Windows names a different place than the person meant when the path crosses a junction] → Win32 resolves it the same way before the agent sees it, so Brindle and the agent agree.

## Migration Plan

None to run. Lands after `agents-clear-rename` (PR #238). Rollback is a revert: no file or message an older build reads changes shape, and a recent list already normalized stays readable.

## Open Questions

- Whether Windows case folding should follow NTFS's upcase table rather than Unicode lower case. Recommendation: Unicode lower case now; revisit only if a real directory pair differs, since the table changes neither the specs nor the tasks.
