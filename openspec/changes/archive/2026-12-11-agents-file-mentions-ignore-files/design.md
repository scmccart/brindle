# Design

## Context

See proposal.md for why. Facts this design rests on, from main at 09a38877 (2026-12-11):

- **The walk** (`remote-agent/src/server/core/files.rs`, pure, `agents-file-mentions` decisions 1 to 3): `search(query, read, out_of_time)` walks breadth first from the session's directory through a directory reader (`read(dir) -> io::Result<Vec<DirEntry>>`, `dir` relative with `/`) and a clock probe checked before each directory. It leaves out hidden entries (unless the query starts with `.`), never descends `SKIPPED`, never follows a link (`EntryKind::{File, Dir, Other}`: a link is a `File` only when it leads to one, never a `Dir`), and stops at `SEARCH_DEPTH` (16), `SEARCH_ENTRIES` (50,000) or the probe, with `partial`.
- **The shell** (`server/core/finder.rs`): a worker thread per search (`process R8`'s stated exception) runs `walk`, which passes `platform::files::read_dir(&below(root, dir))` and a deadline of `SEARCH_TIME` (250 ms). `look_up` (the directory picker) already uses `std::fs` (`Path::is_dir`) beside the platform reader, so `std::fs` reads in the core's shell are an existing pattern; what is platform-specific (the hidden attribute, reparse points) stays in `server/platform/{unix,windows}/files.rs`.
- **Dependencies** (`ports R3`, `tests/architecture.rs`'s `crates_below_the_app_name_only_their_allowed_dependencies`): the helper's list is closed. `Cargo.lock` holds `regex` and `walkdir` (gpui's) but not `ignore` or `globset`; AGENTS.md allows a new crate only through `cargo update -p` for it alone.
- **git's behaviour**, checked with git 2.53 while writing this design: a trailing `\r` is dropped; trailing spaces are trimmed unless escaped (`sp\ ` matches `sp `); an unclosed `[` and a trailing `\` never match; `\#` and `\!` are literal; `b/f` in the root's `.gitignore` matches `b/f` but not `sub/b/f`; `foo/` matches a directory `lib/foo` but not a file `foo`; `!keep.tmp` in `sub/.gitignore` takes back `*.tmp` from the root's; a repository nested inside doesn't read the outer one's `.gitignore` (`*.tmp` outside, `a.tmp` listed inside); `a/**/c`, `**/deep`, `doc/**`, `x/*.o` and `[[:digit:]]*.n` behave as gitignore(5) says. The unit tests pin these answers.

## Goals / Non-Goals

**Goals:**
- A search leaves out what `git status` (for `.gitignore` and `info/exclude`) and `rg` (for `.ignore`) leave out, for the patterns and files people write.
- Every read and every match is bounded; a bound or a broken file shows more files, never fewer.
- The decisions stay pure (`fcis R1`–`R3`): the walk and the matcher take bytes and entries, never a path to open.

**Non-Goals:** the user's global excludes (`core.excludesFile`, `~/.config/git/ignore`) and anything else needing git's config; `.rgignore`, `.fdignore` and other tools' own files; `info/exclude` behind a `.git` file (worktrees, submodules); git's index (a tracked file that matches a pattern is still left out here, as `rg` leaves it out); turning ignore files off for a search or a profile; checking whether the session's directory itself is ignored; any wire, client or UI change; changing the search's existing bounds.

## Layer map

| Part | Kind | Crate and module |
| --- | --- | --- |
| gitignore's patterns: parsing an ignore file's bytes into rules within bounds, matching one path, case folding | pure (whole module) | `brindle-remote-agent`, `remote-agent/src/server/core/ignore.rs` (new) |
| Which ignore files apply where (the scope chain), the repository's root above the session's directory, precedence, leaving ignored entries out, the per-entry clock | pure (whole module, existing) | `remote-agent/src/server/core/files.rs` |
| Reading a directory's entries (unchanged), an ignore file's bytes (regular files only, at most the bound plus one byte), the directories above the session's directory and their `.git` | shell (the search's worker) | `remote-agent/src/server/core/finder.rs`'s `Disk` (a `files::Tree`) over `platform::files::read_dir`, `platform::files::open_regular` and `std::fs` |
| Opening an ignore file without following a link and without waiting on a FIFO | platform seam | `server/platform/{unix,windows}/files.rs`'s `open_regular` (new) |

No crate reference and no closed dependency list changes (`ports R1`, `R3`). "Is this a regular file, not a link" is first `std::fs::symlink_metadata(..).is_file()` on both platforms (a Windows junction is a directory, so never a regular file). The open itself is one new seam item, `platform::files::open_regular` (architecture review, nit 4): on Linux `O_NOFOLLOW | O_NONBLOCK` and a check of the opened file's metadata, so a link or FIFO swapped in after the look is refused and never waited on for a writer; on Windows `FILE_FLAG_OPEN_REPARSE_POINT` and the same check. Its `cfg`s stay in the seam (`ports R4`/`R5`). `ignore.rs` joins fcis's "Whole pure modules" table and `PURE_MODULES` (`fcis R7`, `ports R7`); `the_pure_modules_read_nothing_ambient` checks it.

## Decisions

### 1. Our own matcher, no dependency (open question 2; decided by the implementer, flagged)

`ignore.rs` parses gitignore's grammar and matches with a token NFA run over the path's characters (a state set per position, no backtracking), so a pattern such as `*a*a*a*a*b` costs at most its length times the path's, never an exponential search.

- *Rejected: the `ignore` crate.* It walks and opens files itself, so the walk's IO would move into a library and out of the shell's bounds (`fcis R1`–`R3`, and the per-read checks of decision 6 couldn't be made), and its matcher alone (`ignore::gitignore`) still needs `globset`, `regex`, `regex-automata`, `bstr`, `memchr` and `log`. `ignore`, `globset` and `bstr` aren't in `Cargo.lock`, so each would be a `cargo update -p` and a widened `ports R3` list for a helper that is copied to every SSH host and container.
- *Rejected: `globset` alone.* Its glob syntax isn't gitignore's (anchoring, a trailing `/`, negation, trailing spaces and `\` escapes are the caller's), so most of the parser would be ours anyway, plus its regex dependencies.
- **What it supports:** blank lines and `#` comments, `\#` and `\!`; trailing spaces trimmed unless escaped with `\`; a trailing `\r` and a leading byte-order mark dropped; `!` negation; a trailing `/` (directories only); a `/` at the start or in the middle anchoring the pattern to the file's directory, else matching the name at any depth; `*` and `?` (never `/`), `[...]` with ranges, `!`/`^` negation, `\` escapes and the twelve POSIX classes (`[[:digit:]]`; a `[:` with no `:` before the next `]` names none, and its `[` is a member, as git's wildmatch reads `[[:a]b:]]`); `**/` at the start, `/**/` in the middle and `/**` at the end, any other run of `*` read as one `*`. A pattern git can't match (an unclosed `[`, a trailing `\`, an unknown `[:class:]`) is dropped, as git never matches it. Bytes that aren't UTF-8 are read lossily: U+FFFD never matches a listed name (names that aren't UTF-8 are already left out).
- **Case:** exact on a Linux host; without regard to case on a Windows host (git's `core.ignorecase` is on there by default), chosen from `platform::PATH_STYLE` by `ignore::Case::of`. Not read from git's config (non-goal).
- **Pinned against git:** the unit tests are a table of pattern, path and git 2.53's answer (Context), plus the precedence cases of decision 3.

### 2. Which files are read (open question 1; decided by the implementer, flagged)

| File | Where | When |
| --- | --- | --- |
| `.gitignore` | each directory walked, and each directory from the repository's root down to the session's directory | inside a git repository |
| `.ignore` | each directory walked, and each directory from the repository's root down to the session's directory | always (above the session's directory only when it is in a repository) |
| `.git/info/exclude` | the repository's root | its `.git` is a directory |

- **A repository's root** is a directory holding an entry named `.git`, of any kind (a directory, or a worktree's or submodule's `.git` file). For the session's directory it is found by the walk's own listing of it, else by looking at most `ABOVE` (32) directories up (`Tree::above`); past the file system's root, a name that isn't UTF-8, or 32 levels, the session's directory is in no repository. Below, a directory holding `.git` starts a repository of its own: the outer repository's `.gitignore` and `info/exclude` stop applying inside it (git, checked), and its own apply.
- **Outside a repository** `.gitignore` is not read, as git and `rg` don't; `.ignore` is (it is `rg`'s and `fd`'s, not git's), in the session's directory and below.
- **`.ignore` above the session's directory** is read only from the levels between it and its repository's root, and none above outside a repository. `rg` reads every parent's `.ignore` up to the file system's root; this doesn't, so a search looks above only to find the repository, and an `.ignore` in a home directory or `/` doesn't hide a project's files. The specs say so (architecture review, finding 3: the requirement had read "the `.ignore` of each directory").
- **Only from the listing:** below the session's directory an ignore file is read only when its directory's listing has the name as a `File` entry, so a directory without one costs no extra call. Above, the three names are asked for directly, at most 32 + 3 reads, once per search.
- *Rejected:* the global excludes (they need git's config, its `include`s and `XDG_CONFIG_HOME`, and hold editor and system clutter, not a project's output); `.rgignore` (one tool's); following a `.git` file's `gitdir:` to its common directory's `info/exclude` (two more reads outside the tree for a rarely used file).

### 3. Precedence (open question 2; decided by the implementer, flagged)

For each entry, in this order, the first file whose rules match decides, and within a file its last matching rule: a `!` rule keeps the entry, any other leaves it out.

1. `.ignore` files, the entry's own directory's first, then each directory above, up to the session's directory and, in a repository, its root;
2. `.gitignore` files the same way, from the entry's directory up to the repository's root, only within the repository the entry is in;
3. that repository's `info/exclude`.

This is `rg`'s order (its `ignore` crate: `.ignore` over `.gitignore` over `exclude`), and within `.gitignore` it is git's. A directory left out is never descended, so nothing inside it can be taken back (git's rule). A rule is matched against the entry's path relative to the directory of the file it came from: below the session's directory, the path with that directory's prefix taken off; above it, the session's directory's path below that directory joined in front (so `/dist` in the repository's root never matches `crates/core/dist` for a session in `crates/core`, and `dist/` does).

- **The fixed `SKIPPED` list stays** (open question 4), checked first: it costs nothing, and it keeps a tree with no ignore file from being walked into `node_modules`. A `!target/` can't take it back; Attach File can name a file there, as today.
- **The hidden rule stays** and comes first: a query starting with `.` shows hidden entries the ignore files keep, never ones they leave out.
- **No opt-out** (open question 4): no `@!` prefix (the mention word's characters would change in Brindle and the wire would need a flag) and no profile key. A file the project ignores is still attached with Attach File. *Rejected* as more surface than the case it serves.

### 4. Bounds (open question 3; decided by the implementer, flagged)

| Bound | Value | Past it |
| --- | --- | --- |
| `IGNORE_FILE_BYTES` | 256 KiB per file | the file is passed over (read at most one byte past it) |
| `IGNORE_FILE_PATTERNS` | 4,096 patterns per file | the file is passed over |
| `IGNORE_LINE_BYTES` | 1,024 bytes per line | the file is passed over |
| `IGNORE_PATTERNS` | 16,384 patterns in force for one path | a deeper file that would pass it is passed over |
| `SEARCH_IGNORE_BYTES` | 2 MiB of ignore files kept across one search | a file that would pass it is passed over; once spent, none is read |
| `SEARCH_IGNORE_PATTERNS` | 65,536 patterns kept across one search | as above |
| `IGNORE_MATCH_STEPS` | 4,194,304 (2²²) matching steps for one path against every pattern in force | the path is taken as no pattern's: listed (descended, for a directory) |
| `ABOVE` | 32 directories looked at above the session's directory | no repository |
| time | the search's `SEARCH_TIME` (250 ms), checked before each directory, entry, ignore file read and level looked at above | the walk stops, `partial` (a read or a look above not made is as if nothing were there) |

- **Passed over whole**, never cut: reading the first part of a file could keep a `*` and drop the `!` after it, hiding a file git shows. Passing a file over shows more, which a user can see and narrow with the query. An unreadable file (permissions, removed between the listing and the read, a link) is passed over the same way.
- **The clock is checked before each entry** as well as before each directory: a directory of 50,000 entries mustn't run past the deadline. `Instant::now` per entry is noise beside a directory read. The entry bound is unchanged, and ignore files don't count as entries. It is also checked before each ignore file read and each level looked at above the session's directory (architecture review, finding 2), so a slow or hung file system can't hold the look above past the deadline by more than one call.
- **One entry's matching is bounded by work, not time** (architecture review, finding 1): the counts above bound how many patterns are in force, not how long they are, and matching costs each pattern's tokens times the path's characters, so a hostile repository (about 97 files in force, each 256 KiB of `*a*a…` lines) could make one entry cost minutes, past the clock checked between entries. `ignore::Steps` counts the work instead: a step is one pattern's tokens tried at one character (plus one per pattern tried), and `IGNORE_MATCH_STEPS` (2²², an estimated 5 to 15 ms in a release build, so one entry overshoots the deadline by at most that) is spent across every file in force for one entry. Past it `Patterns::verdict` returns `OutOfSteps` and the entry is taken as no pattern's, so listed: the bound shows more, as every other bound here does. Real files never reach it (16,384 patterns of `*.ext` against 20-character names cost about 2 M steps; most patterns die at their first character). *Rejected:* a bound on pattern bytes in force (to keep a single match cheap it would have to be a few hundred tokens against a 12 K-character path, below real `.gitignore`s); passing the clock into `Scope::ignores` or the matcher (it makes `ignore.rs` read the clock through a probe, makes the answer depend on timing, and a single 256 KiB file would still need a check per pattern). A count keeps `ignore.rs` pure and deterministic, so the test is a hostile pattern set and a long name, with no timing assert.
- **Why these numbers.** A hand-written or template `.gitignore` is a few KiB and a few hundred patterns; 256 KiB and 4,096 leave a wide margin for generated ones while keeping a parse short. 1,024 bytes is past any real pattern, and with paths of at most 4 KiB keeps one match small. 16,384 in force is four files at their maximum.
- **A bound across the whole search** (security review): `IGNORE_PATTERNS` bounds one chain of directories, but each sibling directory with an ignore file has its own `Scope`, and every queued directory holds its scope through its `Rc`, so a repository of many directories, each with a 256 KiB `.gitignore`, could have one search hold one per directory it reached, bounded only by the entry and time bounds. A search's `Budget` pays for every file it keeps: 2 MiB (eight files at their maximum) and 65,536 patterns (four chains at `IGNORE_PATTERNS`, sixteen files at their pattern maximum; it bounds what bytes can't, many short patterns each costing a rule's allocation). A file's patterns take several times its bytes in memory, so a search's stay within tens of MiB at worst, and real repositories' ignore files together are tens of KiB (a monorepo's thousand small ones about 1 MiB). The next file is read at most up to what is left, a file that wouldn't fit is passed over (nothing paid), and once either is spent no file is read. The walk is breadth first, so the shallow files, which hide the most, are the ones kept. As with every bound here, a file passed over shows more, and the answer isn't `partial` for it: the whole tree was walked. It is decided in `files.rs` (pure), from counts, not the clock.

### 5. Where the decision lives (open question 5)

`files::search(query, case, tree)` takes a `Tree`, a trait with four methods: `entries(dir)` (the directory reader as before), `bytes(place, limit)` (an ignore file's bytes, `Place::Below(path)` or `Place::Above { up, path }`), `above(up)` (the name of the directory below it on the way to the session's directory, and what its `.git` is, or `None`) and `out_of_time()`. A trait replaces the closures because the walk now needs four readers that share the shell's root and deadline. The walk keeps, per queued directory, an `Rc<Scope>`: the rules its own ignore files gave, its base, whether it is a repository's root, and its parent's scope, so a directory with no ignore file shares its parent's. `ignore::Patterns::parse(bytes, case) -> Result<Patterns, Skipped>` and `Patterns::verdict(path, dir, &mut Steps) -> Result<Option<Verdict>, OutOfSteps>` are the matcher (it folds the path itself, from the case it was parsed with, so a caller can't hand it an unfolded one); `Verdict::{Ignored, Kept}` and `Skipped::{TooLarge, TooManyPatterns, LineTooLong}` are closed enums, so a rule set past its bound can't be built (`types R1`).

The shell (`finder.rs`'s `Disk`) only reads: `entries` is `platform::files::read_dir`; `bytes` opens a path only when `symlink_metadata` says it is a regular file in a directory that isn't a link (the directory matters for `.git/info`, which no listing has shown), through `platform::files::open_regular`, and reads at most `limit + 1` bytes (`Read::take`); `above(up)` is `root.ancestors().nth(up)`, lexical (no `..` resolved through the file system), and `symlink_metadata` of its `.git`. It decides nothing. A `..` in the session's directory is kept, not resolved lexically (past a link that would name another directory): the look above stops at it (`Path::file_name` of `x/..` is `None`) and finds no repository, which lists more files, never fewer (architecture review, nit 7).

### 6. Hosts (open question 6)

The core runs on the agent's host, so a local, SSH or container session reads that host's ignore files with that host's rules; nothing is added to the wire (`process R4`–`R7` untouched: no message, field, version or transcript). On Windows the patterns match without regard to case (decision 1), and the paths matched are the walk's, with `/`, as gitignore's patterns are written.

### 7. Failures (`railway R3`, `R5`, `R6`)

| Failure | Shown |
| --- | --- |
| An ignore file too large, too many patterns, a line too long, unreadable or a link | nothing: the file is passed over and its files listed, as an unreadable subdirectory is passed over today |
| A pattern git can't match | nothing: the pattern is dropped, as git never matches it |
| Out of time while reading or matching | the answer's `partial`, as today |
| One entry's matching past `IGNORE_MATCH_STEPS` | nothing: the entry is listed, as if no pattern matched it |

No byte of an ignore file can panic the parser: it reads bytes lossily, indexes nothing it hasn't bounded, and the unit tests feed it truncated escapes, classes and every byte value. A panic would still be caught by the worker's `catch_unwind` and answered `the search failed` (`process R3`).

### 8. Restarts, crashes and upgrades (`process R1`–`R3`, `R12`)

Nothing new is kept: ignore files are read per search and dropped with it. A core restart or upgrade loses searches in flight, as today; a Brindle crash leaves a worker running for at most `SEARCH_TIME`. An older core answers without reading ignore files, and a newer one with; Brindle can't tell and needn't.

## Risks / Trade-offs

- [A tracked file that matches a pattern is left out, where git would show it] → `rg` does the same; Attach File takes it.
- [Global excludes and worktree `info/exclude` aren't read] → they rarely hold a project's output; a user can put the pattern in `.ignore`.
- [A matcher of our own can differ from git] → the unit table is git's answers; a difference shows a file or hides one in a list, never changes what is attached.
- [The session's directory inside an ignored directory] → its files are listed, as `rg` lists them run from there.
- [A home directory kept as a dotfiles repository whose `.gitignore` says `*` hides every file of a directory under it that isn't a repository of its own] → `git status` and `rg` there hide them too; a project with its own `.git` starts afresh (decision 2).
- [Reading ignore files costs time on a slow file system] → one read per ignore file that the listing shows, inside the 250 ms bound.

## Migration Plan

Nothing to migrate: no state, no setting, no wire change. An upgraded core reads ignore files from its next search on.

## The implementer's decisions, flagged

Decisions 1 to 5 answer the proposal's open questions 1 to 5 (which files, how faithful, the bounds, no opt-out with the fixed list kept, where the decision lives), and decision 6 question 6; each is decided by the implementer and flagged for review. The dependency question (decision 1) chose a matcher of our own over `ignore`/`globset`.
