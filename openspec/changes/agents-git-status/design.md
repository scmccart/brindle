# Design

## Context

See `proposal.md` for why. Today (research of the feedback batch, section C, at `0fb8590e`):

- **The label.** Only agent zones show `host:dir`: the dock's breadcrumb row above the prompt input (`agents-zone-breadcrumb`, gap G23), built by `agent/view.rs`'s `crumb_root_of` with `agent::directory::directory_label` (`A8:~/src/api`, cut past 40 characters, the full path as tooltip), drawn by `AgentView::trail` as a `Breadcrumb`; `Breadcrumb::badge` (G26) puts one `Badge` after an item's text; the row's end holds the background-work dropdown (`agents-air-background-work`). The directory is `Agent::directory()`, fixed per session (the spawn's, or the listing's for a resumed one). Terminal zones have no such label.
- **The dock.** `AgentView::render` stacks the dock in one `chat_inset(ChatInset::Dock)` column (`brindle-ui`'s chat primitive: `flex_col`, `gap_2`, outside the scroller): the plans, the alert, the login row, the suggestion, the breadcrumb's row (`trail`, a plain flex `div` with no styling of its own), then the prompt input, absent while a subagent shows (the breadcrumb's row then the dock's last row). The breadcrumb names the shown subagent (`children::trail`); the directory crumb is the same for every conversation.
- **The core's workers.** `process R8`'s exception lets the core run bounded worker threads for file system work: file searches (`files.rs`, `SEARCH_TIME` 250 ms), directory lookups (`dirs.rs`, `LOOKUP_TIME` 250 ms), agent file reads and ledger saves, at most `MAX_SEARCHES` (4) at once, each taking values in, sending one value back on a channel and waking the loop, under `catch_unwind`. None spawns a child process.
- **Optional requests.** `WELCOME`'s `find_files?`, `find_dirs?`, `clear?`, `usage?`, `manage?`, `background?` say what a core takes; a client sends a request only to a core that said so (`terminal-server`, "The core says which optional requests it takes").
- **Message numbers.** Client messages are below 32 and from 64; the highest is `USAGE` (78). Core messages are 32 to 63; the highest is `USAGE_LEDGER` (49). No open change on this branch claims 79 or 50 (checked 2026-12-17).
- **Dependencies.** No git crate is in `Cargo.lock`; `brindle-remote-agent`'s dependency list is closed (`ports R3`). The core already starts programs (agents, client terminals) through its platform seam.

## Goals / Non-Goals

**Goals:**

- The repository's state where the agent works, on the agent's host, as the agent's user sees it.
- Bounded in time, output and concurrency, never blocking the core's loop or Brindle's UI thread, never racing the agent's own git commands for the index lock.
- Every outcome a closed value, shown in the zone.

**Non-Goals:**

- Terminal zones (D3.1): out of scope by the user's choice (2026-12-18: agent zones only), with no follow-up planned.
- Acting on the repository (switching branches, staging, committing).
- A file system watch, here or remotely.
- A git library (`gix`, `git2`): a large addition to a closed dependency list and the seeded `Cargo.lock`, for what one process run gives.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| `GitStatus` (with `command?`), `Git`, `GitState`, `GitRepo` (with `changed`), `Head`, `WELCOME.git`; `check_git_command` (a command's shape: a program, at most `MAX_GIT_COMMAND_WORDS` words, each bounded) | codec and shared types (`process R6`) | `brindle-remote-protocol`, `remote-protocol/src/client.rs` |
| The porcelain-v2, `rev-parse` and `--shortstat` parsers; `plan` (which commands, the `-uno` retry); `invocation` (a command's program and words before a step's arguments); the environment a read runs in | pure (`fcis R1`; `railway R5`) | `brindle-remote-agent`, `remote-agent/src/server/core/git.rs` (new, in `PURE_MODULES`) |
| `GitWatchers`: each directory's schedule, who asked it, the command its reads run, `MAX_GIT_WATCHES` per client with the oldest dropped, the reads waiting for a place, and dropping a due read no client watches | pure (`fcis R1`–`R3`) | `remote-agent/src/server/core/git.rs` |
| The git worker: runs the plan's commands, folds their outcomes | server role worker (`process R8`) | `remote-agent/src/server/core/git_reads.rs` (a thin shell over `GitWatchers`; `finder.rs` keeps only the shared `ChildPlaces`, as `usage.rs` is the usage reader's shell) |
| `run_bounded`: start a program with no window, stdin null, in its own process group (Unix) or a kill-on-close job object (Windows), read at most a cap, kill the whole tree at a deadline; `Trees`, the runs in flight, killed at the core's exit | platform seam (`ports R4`, `R5`), **built by `agents-usage-antigravity` and reused here** | `remote-agent/src/server/platform/bounded.rs` and `{unix,windows}/bounded.rs`; its outcome `RunOutcome` in `remote-agent/src/program.rs` (Band 2) |
| `ChildPlaces`: the core's places for workers that start a program, apart from the finder's | server role (loop), **built by `agents-usage-antigravity` with the git kind declared** | `remote-agent/src/server/core/finder.rs` |
| Handling `GIT_STATUS`, `WELCOME.git` | server role (loop) | `remote-agent/src/server/core/` |
| Sending `GIT_STATUS` with the command, routing `GIT`, settling every earlier ask of its directory (decision 5) | client (`types R9`: envelopes only here) | `brindle`, `src/server/client` |
| `[agent] git_command`, parsed and checked at the boundary (decision 1) | config (`types R5`, `railway R6`) | `src/config.rs` |
| `GitSchedule` (when a directory is read: triggers, the 5 s spacing, the trailing read) | pure (`fcis R1`–`R3`) | `remote-agent/src/server/core/git.rs` |
| Tool-call ends and turn ends from the agent's reducer as triggers; the loop's wake-up deadline; starting and finishing reads as `GitWatchers` says | server role (loop) | `remote-agent/src/server/core/` (`agents.rs` feeds the triggers) |
| `GitWatch` (when a zone asks), `GitView` and `RowTone` (what the row and card show) | GPUI-free model (`fcis R1`, `R5`) | `src/agent/model/git.rs` (new) |
| The git row's fit (which badges a width keeps, decision 7); `repo_name` (whether the row names the repository, decision 6) | pure (`fcis R1`) | `src/agent/model/git.rs` |
| `Badge::secondary` (the reference's variant) and `Badge::label_width` (an outline-size badge's width, for a row that fits badges) | component (`design R5`) | `brindle-ui`, `ui/src/components/badge.rs` |
| The git row, its badges and hover card; the focus event | shell (entity), composes only (`design R5`) | `src/agent/view.rs` |
| The `git` focus stop's word | test instrumentation | `src/pointer_hook.rs` (`AgentStop::Git`) |
| The `--- git` dump line | GPUI-free model | `src/agent/model/dump.rs` |

## Decisions

### 1. The host's core runs git (D3.2; `process R8`, `ports R3`)

The state is read where the directory is, by the core that runs the agent, local or remote, as directory lookups are (`agents-directory-picker` decision 5): one path for every host, the agent's user and file system. Brindle never runs `git` itself.

The worker runs, in the directory, with stdin null, `LC_ALL=C`, `GIT_OPTIONAL_LOCKS=0`, `GIT_TERMINAL_PROMPT=0` over the core's environment:

1. `git --no-optional-locks status --porcelain=v2 --branch -z --untracked-files=normal`
2. `git rev-parse --path-format=absolute --show-toplevel --git-dir --git-common-dir --show-prefix` (the prefix is the directory's path below the top level, an empty line at the top level itself)
3. `git --no-optional-locks diff-index --shortstat HEAD` (skipped for an unborn branch; the plumbing command, since porcelain `git diff` refreshes the index and writes it back under `index.lock` whatever `--no-optional-locks` says, which the index test found with git 2.53)

`--no-optional-locks` keeps git from taking `index.lock` to refresh stat data, so the probe never makes an agent's own `git commit` fail. Over the core's environment the worker also clears git's repository-local variables (`git rev-parse --local-env-vars`: `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`, `GIT_CONFIG_PARAMETERS`, `GIT_CONFIG_COUNT` and the `GIT_CONFIG_KEY_*`/`GIT_CONFIG_VALUE_*` pairs, and the rest of that list, plus `GIT_NAMESPACE`), so a core started from inside a repository or a hook reads the zone's directory and nothing else. A program that can't be started is `NoGit`.

**The command is the user's** (`[agent] git_command`, the user's answer of 2026-12-19). The reads run the repository's own config, as any `git status` there does: an fsmonitor hook (`core.fsmonitor`) runs on each status, and a clean filter (`filter.<driver>.clean`) runs on a file whose stat data is stale. The user's rule: don't turn that off in Brindle, since fsmonitor speeds git up where it is set, but let the user change the command. So `git_command`, a key of the config file alone (no settings dialog row), is an argv list, the program first, default `["git"]`; its words go before each step's own arguments (`["git", "-c", "core.fsmonitor=false"]` runs `git -c core.fsmonitor=false --no-optional-locks status …`). Brindle parses it at load (`types R5`): an empty list, an empty program, a program that is a relative path (a `/` or `\` in it, or a drive prefix, without being absolute: a Unix child resolves it against the repository and a Windows one against the core's directory, so it would name different files; a bare name on `PATH` or an absolute path, Unix or Windows, is allowed, by a string rule, not `std::path::Path`), more than `MAX_GIT_COMMAND_WORDS` (16) words, or a word over `MAX_DIR_PATH` bytes or holding a NUL is a config error, which the config line shows while the defaults apply (`railway R6`). Each `GIT_STATUS` carries it (decision 4); the core checks the same shape (`check_git_command`) and refuses a bad one with `ERROR`, and runs it with the platform's program lookup, so `git` is found on the core's `PATH` and a program the host hasn't got is `NoGit`. A directory's reads run the command of its latest ask; one watched only through an agent session runs its first watcher's latest command, else `["git"]`. The key adds no power: a client could already start any program on its host (`SPAWN`), so the core checks only the shape, not the program. Step 1 timing out is retried once with `--untracked-files=no` and the result marked `untracked: None`; step 1 failing with git's error (exit 128, `fatal: not a git repository`) is `NotARepo`, any other error `Refused(message)`; the second timeout is `TimedOut`. Steps 2 and 3 failing or timing out leave their fields `None`, never failing the whole read.

### 2. Bounds (`process R8` rule edit)

Each command has `GIT_TIME` (2 s) wall time, after which the child is killed and reaped; at most `MAX_GIT_OUTPUT` (1 MiB) of stdout is read (a longer status sets `partial` and counts what it read; stderr cut alone doesn't) and 16 KiB of stderr; a read is at most four commands (the retry included), so at most 8 s of git's time. `run_bounded` (built by `agents-usage-antigravity`) waits at most `AFTER_KILL` (2 s) after a kill for the pipes to close, so a command holds its place at most 4 s and a read at most 16 s. The worker runs under `catch_unwind` (`process R3`). A read in flight when its directory's last watcher leaves is dropped with no answer, its child ending at the worker's deadline; when the core exits (a stop, a step-down for an upgrade, idleness), the git reader's `Trees` is closed with the usage readers' in `Core::shutdown`: what runs is killed, and a run that starts after (a worker that had its place but not yet its child) is killed as it starts, so no `git` outlives it.

**Workers that start a program get places of their own.** This change brings the first worker kind that starts a child process; `agents-usage-antigravity` (`agy usage`, at most 20 s) adds another and refers to this decision. On the finder's `MAX_SEARCHES` (4) places, four such reads would hold file searches, directory lookups, agent file reads and ledger saves for up to 20 s. So they take `ChildPlaces` instead: `MAX_CHILD_READS` (2) places, waiting for one when both are taken, of which a usage reader may hold at most one. The combined worst case is then:

- file searches, lookups, agent file reads and ledger saves never wait on a child-process worker (their four places are untouched);
- a git read waits at most one other git read's bound (8 s) for a place, since one place is always free of usage readers;
- a usage read waits at most the longest usage read (20 s) plus nothing else, its own place being the one usage readers share;
- the core has at most two child processes (each with its tree) running for readers at once, each killed with its tree at its deadline.

`process-architecture.md`'s R8 gains, in this change, the child-process kind, `MAX_CHILD_READS` and the rule that a usage reader holds at most one of its places; each later reader change adds only its own time and work bounds to that sentence. The exception's end gains: "or, for workers that start a program, if the core gains a readiness-driven child-process source".

**Reused, not rebuilt.** `agents-usage-antigravity` landed first in the stack and built `run_bounded`, `Trees`, `RunOutcome` (`remote-agent/src/program.rs`), `ChildPlaces` with the git kind, and R8's sentence on workers that start a program with its end clause; this change adds the git reader's own bounds to that sentence and nothing to the seam.

**The tree, not just the child** (`ports R4`, `R5`). `run_bounded` starts the program in its own process group on Unix (`setpgid`, `SIGKILL` to the group at the deadline, then reaped) and in a job object with kill-on-close on Windows (`TerminateJobObject` at the deadline). So a `.cmd` or `.ps1` shim's child, such as `agy` installed through npm, goes with it. Tested on both platforms with a child that starts a grandchild and sleeps.

The core also refuses a `GIT_STATUS` with a relative path or a path over `MAX_DIR_PATH`. A directory never has two reads running at once, whoever asked (decision 5).

### 3. A pure parser (`fcis R1`, `railway R5`, `types R1`)

```rust
pub enum Head { Branch(String), Detached { oid: String }, Unborn(String) }
pub struct Upstream { pub name: String, pub ahead: u32, pub behind: u32, pub gone: bool }
pub struct Worktree { pub name: String, pub path: String, pub main: String } // only for a linked worktree
pub struct GitRepo {
    pub head: Head,
    pub oid: Option<String>,          // None for an unborn branch
    pub upstream: Option<Upstream>,
    pub worktree: Option<Worktree>,
    pub top: Option<String>,          // the top-level directory, absolute, as git resolves it (symlinks resolved)
    pub prefix: Option<String>,       // the directory below `top`; "" at the top level; None: step 2 failed
    pub staged: u32, pub unstaged: u32, pub conflicted: u32,
    pub untracked: Option<u32>,       // None: not counted (the -uno retry)
    pub changed: u32,                 // files with any change: each entry once, however many counts it is in
    pub lines: Option<(u32, u32)>,    // added, removed against HEAD; None: unknown
    pub partial: bool,                // output past MAX_GIT_OUTPUT
}
pub enum GitState { Repo(Box<GitRepo>), NotARepo, NoGit, Refused { message: String }, TimedOut }
```

`Repo` holds a `Box` so `ToClient` stays small (clippy's `large_enum_variant`); the wire is the same. `Head`'s variants are structs on the wire (`Branch { name }`, `Detached { oid }`, `Unborn { name }`), and the lines a `GitLines { added, removed }`.

`parse_status(&[u8]) -> Result<Status, ParseError>` reads the `-z` records: `# branch.oid` (a sha or `(initial)`), `# branch.head` (a name or `(detached)`), `# branch.upstream`, `# branch.ab +A -B`; entries `1`/`2` (XY: X ≠ `.` staged, Y ≠ `.` unstaged; a `2` entry consumes its second path), `u` (conflicted) and `?` (untracked); `!` ignored. `changed` counts each `1`, `2`, `u` and `?` entry once, so a file staged and changed again is one changed file, while `staged` and `unstaged` each count it. Paths are never kept, so their bytes needn't be UTF-8. A branch with an upstream line and no `ab` line is `gone`. Counts saturate. A malformed record is a `ParseError` answered as `Refused` with the parser's reason, never a panic. `parse_rev_parse` gives `top`, `prefix` (`--show-prefix`'s line without its trailing `/`) and the worktree: linked when `git-dir ≠ git-common-dir`, named by `git-dir`'s last component under `worktrees/`, the main worktree being `git-common-dir`'s parent. `parse_shortstat` reads `N insertions(+)`, `M deletions(-)`, either absent.

Every function is unit-tested on fixtures captured from real git (`remote-agent/src/server/core/git/fixtures/`): a clean branch, detached, unborn, ahead and behind, a gone upstream, staged and unstaged, a rename, conflicts, untracked, a submodule entry, a path with a newline and one not UTF-8, a linked worktree, `rev-parse` at the top level and in a subdirectory (empty and non-empty prefix), a bare `--shortstat` with only insertions, and truncated output.

### 4. The wire (D3.5; `process R4`–`R6`)

- `GIT_STATUS` (client → core, **79**): `req, dir, command?`; `command` is the reads' argv list, the program first (decision 1), absent meaning `["git"]`; Brindle always sends it. One that fails `check_git_command` is refused with `ERROR`.
- `GIT` (core → client, **50**): `req?, dir, state`, sent to each of the directory's watchers whenever a read of it ends (decision 5); `req` is the asker's, present only in the copy to a client whose `GIT_STATUS` that read answers, absent in a pushed one; `state` a JSON object tagged `kind`: `repo` (with `GitRepo`'s fields, absent ones omitted), `not_a_repo`, `no_git`, `refused` (`message`), `timed_out`.
- `WELCOME.git?`, set only on a connection that negotiated 4 by a core that reads git state.

These amend client protocol 4 in place, per the user's rule that protocols aren't binding while the user is their only consumer, even though 0.4.0 shipped protocol 4 (as `FIND_DIRS`, `USAGE` and `AGENT_REWIND` were added before it shipped). Versions meeting: a new client and a core of 0.4.0 or earlier: no `git` in `WELCOME`, so no request is sent and the zone shows `Unsupported` (decision 6); an old client and a new core: never asks. The alternative is protocol 5, which would also carry nothing else.

The largest `GIT` (a branch name and paths up to `MAX_DIR_PATH`) and the largest `GIT_STATUS` (a directory and 16 words, each up to `MAX_DIR_PATH`) fit one frame, the second by a const assertion. Transcripts in `remote-protocol/tests/transcripts.rs`: `client-git-status`, `client-git-status-command` (a wrapper answered, a missing program answered `no_git`, an empty command refused), `client-git-repo` (every field, `top`, `prefix` and `changed` included), `client-git-repo-partial` (no untracked, no lines), `client-git-pushed` (no `req`), `client-git-not-a-repo`, `client-git-no-git`, `client-git-refused`, `client-git-timed-out`, and `client-welcome-git`; existing `WELCOME` transcripts unchanged. Both decoders join `fuzz.rs`; `GitState`'s decoder takes an unknown `kind` as an error, not a panic.

A core restart, a Brindle crash and an upgrade: nothing is stored on the host (schedules and watchers live in the core's memory); Brindle asks again on reattach, as on opening, and the next tool call or turn end reads again (`process R2`, `R12`).

### 5. When the state is read (D3.4, revised by the user 2026-12-18; `fcis R1`–`R3`; `process R8`, `R13`)

The user's rule: follow the agent's edits, "after each agent turn ends, but no less than 5 seconds between refreshes". In ACP a turn is one `session/prompt` until its stop reason, and the agent's edits happen inside it as tool calls, so a read follows each tool call that finishes as well as the turn's end. There is no timer.

**Triggers.** A directory's state is read on:

- a tool call finishing: the agent's reducer folding a `tool_call` or `tool_call_update` to status `completed` or `failed` (`acp/reduce/tools.rs`, seen by the core's shell as `Event::ToolChanged` with that status), for any tool kind and any thread, subagents included; no guess at which kinds touch files;
- a turn ending: the reducer's `TurnState::Ended` (`Moment::TurnEnded`, from the prompt's stop reason or a cancel);
- a client's `GIT_STATUS`, which Brindle sends when a zone opens, when its directory changes, and when it gains focus (which catches changes made elsewhere, such as a commit in a terminal).

**One schedule per directory, in the core.** The scheduler lives in the host's core, one per directory, not in Brindle per zone. The core is shared by every client and every zone on the host, and it is where tool calls and turn ends are reduced, so a schedule there gives one read per directory per host however many zones, windows or Brindle instances watch it, and needs no round trip to learn that a tool call ended. A per-zone schedule in Brindle would read a directory once per zone and once per client, each with its own 5 s window. A directory's *watchers* are the clients attached to an agent session in it and the clients that sent `GIT_STATUS` for it (at most `MAX_GIT_WATCHES` (64) directories per client, the oldest dropped; all dropped when the client leaves); every read's `GIT` goes to all of them, with `req` in the copy to each client that asked since the last read started, its latest ask's. A schedule with no watchers and no read running is dropped, and a trailing read that falls due when no client watches its directory any more is dropped with it.

These decisions are one pure model, `GitWatchers` (`git.rs`, `fcis R1`): `ask(client, req, dir, command, now)`, `work_ended(dir, watchers, now)`, `forget(client)`, `next_read()` (the next read waiting for a place, with its command), `finished(dir, now)` (who gets which `req`), `watchers(dir, attached)` and `tick(now, attached)` (the reads due, and the directories dropped). `git_reads.rs` only gathers the attached clients, starts workers and sends what the model says.

```rust
// remote-agent/src/server/core/git.rs (pure, in PURE_MODULES)
pub const GIT_SPACING: Duration = Duration::from_secs(5);
pub struct GitSchedule { last_start: Option<Instant>, running: bool, trailing: Trailing }
enum Trailing { None, Due, At(Instant) }
pub enum Next { Start, WakeAt(Instant), Nothing }
impl GitSchedule {
    pub fn trigger(&mut self, now: Instant) -> Next;  // a tool call ended, a turn ended, a GIT_STATUS
    pub fn finished(&mut self, now: Instant) -> Next; // the running read answered
    pub fn wake(&mut self, now: Instant) -> Next;     // the loop's deadline for this directory passed
}
```

- **Spacing.** At most one read starts per directory every `GIT_SPACING` (5 s), start to start. A trigger at least 5 s after the last start, with no read running, starts one now.
- **Trailing read.** A trigger inside the window isn't dropped: it schedules one read at the window's end (`WakeAt(last_start + 5 s)`), and further triggers before then join it, so the row always ends up reflecting the last change.
- **Never twice.** A read running is never started again; a trigger during it marks one more read due, which `finished` starts at `max(now, last_start + 5 s)`. Triggers during the run all join that one.
- `now` is passed in (`fcis R2`); the loop turns `WakeAt` into its next wake-up deadline and `Start` into a git worker on `ChildPlaces` (decision 2), which keeps the 2 s bound per command, the `-uno` fallback and `MAX_CHILD_READS`.

Unit tests (`git.rs`): a burst of tool calls gives one read now and one trailing read at 5 s; a trigger after 5 s of quiet starts at once; a trigger while a read runs gives one follow-up after it, not before 5 s from the last start; a turn end right after a tool call inside the window joins the same trailing read; a slow read (over 5 s) followed by a due trigger starts at once on finishing; `wake` before its deadline does nothing.

**In Brindle.** `GitWatch` (`src/agent/model/git.rs`) only says when a zone asks: `Trigger::{Opened, DirectoryChanged, Focused}` give an `Ask` unless the zone's host is disconnected or its core is `Unsupported`; at most one ask outstanding per zone (`Asking { req, again }`), a trigger meanwhile asking once more on the answer (the core spaces them anyway). Each ask carries `[agent] git_command` as the config holds it then. The ask goes from the UI thread through the connection's non-blocking writer queue, as `ask_quota` and every other zone request do: a brief lock and no wait, so `process R13` holds. Each `GIT` for the zone's directory, asked or pushed, reaches the model on the zone's event channel (`process R13`). A zone whose host is disconnected asks nothing and keeps its last state.

**Every earlier ask is settled.** The core answers the latest ask a connection made for a directory before a read started; two zones of one connection in one directory each wait on their own ask. So a `GIT` with a `req` settles every ask the connection has waiting for that directory up to that `req`, each zone getting the answer under its own request, and none is left waiting.

**Focus means focus in the active window.** GPUI's `on_focus_in` fires only in an active window, so bringing Brindle's window to the front counts as the zone gaining focus and asks again, which catches a commit made in another application.

### 6. What the zone shows (D3.3; `railway R6`; `types R1`)

Brindle's own outcome adds what the wire can't say:

```rust
pub enum GitShown { NotAsked, Reading, Known { state: GitState, at: SystemTime }, Unsupported }
```

`GitView::of(&GitShown, now) -> Option<RowParts>` decides the git row (pure, unit-tested); `None` is no row at all, taking no height in the dock, which keeps a zone outside a repository or on an older host exactly as it is today, and keeps the dock from showing a row that would only flicker in and out while the first read runs. The failures the user can act on (`no git`, `git error`, `git slow`) keep a muted row. How the row's badges read is one `RowTone { Normal, Stale, Muted }` (`types R1`), the stale and muted tones drawn as `secondary` badges. The changed-files mark is `GitRepo.changed`, files rather than the sum of the counts:

| State | Git row | Hover card |
| --- | --- | --- |
| `Repo` | the repository's name (`brindle`) unless the zone's directory is its top level, then `⎇ main` (or `detached a1b2c3d`, or `main (no commits)`), `wt feature-x` when linked, `↑2 ↓1` when nonzero, `+120 −34` when nonzero, `● 5` when any file changed | the top level's full path, branch, commit, upstream (or "gone"), worktree and main worktree paths, staged / unstaged / untracked / conflicted, lines, "read 12 s ago", "untracked not counted (git took over 2 s)" or "partial" |
| `NotARepo` | absent | none |
| `NoGit` | muted `no git` | "git isn't installed on A8, or isn't on its terminal server's PATH" |
| `Refused` | muted `git error` | git's message, e.g. "detected dubious ownership in repository …" |
| `TimedOut` | the last `Repo` row marked stale, else muted `git slow` | "git status took over 2 s in this directory" |
| `Unsupported` | absent | none (the dump says it) |
| `NotAsked`, `Reading` (first read) | absent | none |

A later read replaces the row; `Reading` after a known state keeps the known row. A row that appears or goes (a first answer, a directory leaving a repository) changes the dock's height, which the existing rule "The breadcrumb keeps the conversation's end in view" now covers for both rows: the conversation's scroller sits above the dock in the zone's column, so a taller dock shortens the scroller, and a scroller following its end stays at its end, one scrolled away keeps its first shown item, as for the breadcrumb today; no new mechanism. The dump gains `--- git zone=ID state=repo repo="brindle" branch="main" ahead=2 behind=1 staged=1 unstaged=3 untracked=1 conflicted=0 added=120 removed=34 worktree="feature-x"` (absent fields omitted; `repo` only when the row shows the name), `state=not-a-repo|no-git|refused|timed-out|unsupported|reading`.

**The repository's name** (D3.3, the user's addition of 2026-12-18). The row starts with the top level's last component, e.g. `brindle  main ↑2 +40 −12 ●5`, so a zone in a subdirectory says which repository it is in. It is left out when the zone's directory is the top level, since the breadcrumb then already ends with that name (`~/src/brindle`, or `…/work/brindle` when `directory_label` cuts it). In a linked worktree, `top` is the worktree's own top level, so the name is that directory's (`feature-x` for `~/wt/feature-x`), beside `wt feature-x`. The decision is pure, in `src/agent/model/git.rs`:

```rust
pub fn repo_name(dir: &str, repo: &GitRepo, style: PathStyle) -> Option<String>
```

`None` when `top` is `None`, when `prefix` is `Some("")` (git's own answer, which holds through symlinks: the zone's `dir` may be unresolved while `top` is resolved), or when `brindle_term_core::directory::same_dir(dir, top, style)` (the normalization directory lookups use: separators, trailing separator, `.`/`..`, case on Windows); else `top`'s last component in `style`. Unit tests: the top level; a subdirectory; a linked worktree's top level and its subdirectory; a Windows path (`C:\src\brindle` against `c:/src/brindle/`); a trailing separator; a symlinked `dir` whose `top` git resolved (prefix empty); `top` absent.

### 7. The view (`design R5`; `process R14`)

The user's answer to G35 (2026-12-18): the git state is a line of its own directly below the breadcrumb's row, not inside it. The dock's rows are then, from the top: the plans, the alert, the login row, the suggestion (each when it shows), the breadcrumb's row, the git row, the prompt input. `AgentView::trail` is unchanged (the directory crumb or the subagent trail, the background dropdown at its end); a new `AgentView::git_row` builds the git row from `GitView`'s parts and `render` adds it to the dock column between `.children(trail)` and `.children(prompt)`, so it needs no `Breadcrumb` change.

- **The same for every conversation.** The row describes the zone's directory, not the shown conversation, so it is drawn the same whether the main conversation or a subagent's shows. While a subagent shows there is no prompt input, so the git row, when it shows, is the dock's last row.
- **One stop, one trigger.** The row is a flex row of `Badge`s inside one `HoverCard` trigger (pointer hover and keyboard focus open it). It is one tab stop, `AgentStop::Git` (`git` on the focus line, `@git` for the pointer hooks), after the breadcrumb row's controls and before the prompt input (or the shown subagent's conversation, which takes the input's place), named "Repository brindle: main, 2 ahead, 5 changed files" ("Repository: main, …" when the name isn't shown, the breadcrumb then naming it). A zone with no git row has no such stop.
- **One line, cut from its end.** The badges never wrap. `GitView::fit(widths, room) -> Vec<bool>` (pure) says which badges the row keeps, from the badges' widths measured in `prepaint` with `brindle-ui`'s `Badge::label_width` (no IO, `process R14`; the app knows none of the badge's metrics): the changed-files mark goes first, then the lines, ahead and behind, the worktree, and the repository's name; the branch's `Badge` stays last and, when it alone doesn't fit, its label ends in an ellipsis (`Badge`'s own label cut). The directory crumb keeps its own cut in the row above (`agent-zones`, "The breadcrumb keeps the conversation's end in view"); the hover card still holds everything.
- `render` reads only `GitView`'s parts, computed when an answer arrives (`process R14`).

### Design system

| Part | Follows | Difference |
| --- | --- | --- |
| The badges (repository name, branch, worktree, ahead/behind, lines, dirty) | Badge (`outline`, and `secondary` for the muted states), https://ui.shadcn.com/docs/components/badge, with lucide icons (`folder-git-2`, `git-branch`, `arrow-up`, `arrow-down`, `circle-dot`) as the icon set has them | none per badge |
| The hover card | Hover Card, https://ui.shadcn.com/docs/components/hover-card, `brindle-ui`'s `HoverCard` | none |
| The git row: a dock row of its own directly below the breadcrumb's row, a flex row of `Badge`s as one `HoverCard` trigger, one line cut from its end | no counterpart: shadcn and AI Elements have no status row above a prompt input, as G23 found for the breadcrumb's row | **approved gap, G35** (approved by the user 2026-12-18 as "a row of its own below the breadcrumb"; it replaces the proposed trailing group inside `Breadcrumb`). A Brindle addition to the dock's layout, like G23: composed in the app from `brindle-ui`'s `Badge`, `HoverCard` and the dock column `chat_inset(ChatInset::Dock)`, with a plain flex `div` for the row (as `trail` has). Nothing joins "Brindle additions" (`design R8`): `Badge` gains `secondary`, the reference's own variant (documented in `ui/README.md`), and `label_width`, a measurement with no styling |

## Risks / Trade-offs

- [`git status` in a huge repository takes seconds] → the 2 s bound, the `-uno` retry, at most one read running per directory and one started per 5 s, however many tool calls finish; reads take a child-process place, not a finder place (decision 2), so slow repositories never delay file searches, and a git read waits at most another git read's 8 s.
- [A repository owned by another user (a container running as root over a bind mount)] → `Refused` with git's own message, shown in the hover card; Brindle doesn't set `safe.directory`.
- [The agent switches branch mid-turn] → the read after that tool call ends (or its trailing read) catches it, within about 5 s.
- [A change made outside the agent, such as a commit in a terminal] → shown when the zone next gains focus or the agent's next tool call ends; with no timer, an unfocused idle zone can show it late, the user's trade for reading only on activity.
- [An agent running many short tool calls] → one read per 5 s per directory at most, each up to 8 s, on a child-process place, never a finder place.
- [`git` on the remote host's login `PATH` but not the core's] → `NoGit`'s text says "or isn't on its terminal server's PATH" (Open Questions).
- [The repository's config runs programs on each read: an fsmonitor hook on every status, a clean filter on a file whose stat data is stale, as for the agent's own `git status`] → kept, by the user's choice (2026-12-19), since fsmonitor makes git faster where it is set; `[agent] git_command` is the user's way to change it, such as `["git", "-c", "core.fsmonitor=false"]` or a wrapper script (decision 1). The README's config reference says so. With `core.fsmonitor=true`, git starts its own `fsmonitor--daemon`, which detaches and outlives the read, its `Trees` and the core, so the core's "killed at exit" guarantee doesn't reach it: the accepted cost of leaving fsmonitor on (user decision, 2026-12-19), as the user's own git starts the same daemon.
- [A child process from the core is new for the finder] → the seam item kills and reaps at the deadline on both platforms and is tested with a sleeping child; Windows starts it with no console window.

## Deviations accepted in review

What the implementation does differently from the first draft, accepted by the architecture review of 2026-12-19, and written into the decisions above:

- `git diff-index --shortstat HEAD`, not porcelain `git diff` (decision 1, step 3).
- `GitState::Repo(Box<GitRepo>)` (decision 3).
- `Badge::secondary` added to `brindle-ui`, and `Badge::label_width` with it (decision 7, Design system).
- The ask sent on the UI thread through the connection's non-blocking queue, not on the background executor (decision 5).
- `GitView::fit` returning `Vec<bool>` (decision 7).
- Focus asking only in an active window (decision 5).
- The view tests' `Zone::take_calls` leaving git asks out, which `Zone::take_git_asks` (and `take_git_calls`, with each ask's command) take.

## Migration Plan

Nothing migrates. Cores without `WELCOME.git` keep working; their zones show no row. Rollback removes the row; older cores never see the messages.

## Open Questions

- Should the core use the endpoint's login-shell `PATH` (which the relay already reads) to find `git`? Recommended if `NoGit` turns up on hosts where `git` is in `~/.local/bin`.
- Zones in one directory share a read: settled by decision 5 (one schedule per directory in the core).
