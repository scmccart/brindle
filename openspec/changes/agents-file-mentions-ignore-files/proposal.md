# Proposal

**Depends on:** `agents-file-mentions` (the terminal server's file search for an `@` word, and its pure walk in `server/core/files.rs`), implemented and archived.
**Next:** nothing depends on it.

**Status: proposal stage.** This change has no design, specs or tasks yet. `agents-file-mentions` left ignore files out (its design decision 4), to be taken further once that change is archived.

## Why

An `@` word in an agent zone's prompt lists the files in the session's directory. The search leaves out hidden entries and a fixed list of directories (`.git`, `.hg`, `.svn`, `.jj`, `node_modules`, `target`, `__pycache__`), but reads no `.gitignore`. In a project whose build output, vendored code or generated files live elsewhere (`dist/`, `build/`, `vendor/`, `out/`, a `.venv`), those files fill the list and use up the search's bounds (50,000 entries, 250 ms), so the files a user means can be missing from a `partial` answer. The user's tools already say what isn't part of the project: `.gitignore`, `.ignore` and the repository's `info/exclude`.

## What Changes

- The terminal server's file search leaves out what the project's ignore files leave out, as `git` and `rg` would, so the list shows the project's own files first and the bounds are spent on them.

Open questions, to answer before a design:
1. **Which files are read:** `.gitignore` at each level, `.git/info/exclude`, the user's global excludes (`core.excludesFile`, which means reading git's config), `.ignore` and `.rgignore`; and whether a directory outside a repository has its `.gitignore` honoured.
2. **How faithful the matching is:** gitignore's patterns (anchoring, `**`, negation with `!`, a trailing `/`, escapes, case on Windows and macOS) written in this repository and tested against git's own behaviour, or a dependency (`ignore`, `globset`), which `ports R3` would have to allow for `brindle-remote-agent` and which `Cargo.lock`'s rule makes costly.
3. **Its cost and its bounds:** each directory's ignore file is read before its entries are listed, inside the same entry and time bounds, and a huge or unreadable ignore file is skipped with what limit.
4. **Whether it can be turned off,** per query (a prefix such as `@!`) or per profile, to find an ignored file such as a generated header on purpose; and whether the fixed list stays when ignore files are read.
5. **Where the decision lives:** the pure walk takes the ignore rules as values (a reader for ignore files beside the directory reader), keeping `fcis R1`–`R3`, and the platform layer only reads.
6. **Hosts:** the same rules over SSH and in a container, where the helper reads the remote repository's files; nothing new on the wire.

## What the full changes already say

- `agents-file-mentions`, design decision 3: what a search lists, and the fixed list of directories never descended. Decision 4: ignore files not honoured, and why (no small faithful parser, no new dependency). Decision 2: the search's bounds.
- `agent-zones`' "Which files a mention lists" (added by `agents-file-mentions`): the requirement this change would modify.

## Capabilities

### New Capabilities
- None expected.

### Modified Capabilities
- `agent-zones`: which files a mention lists, and whether a query can ask for ignored ones.
- `agent-sessions`: only if the search's bounds change.

## Impact

- `remote-agent/src/server/core/files.rs`: the walk, given the rules; a new pure module for gitignore's patterns if they are written here.
- `remote-agent/src/server/platform/{unix,windows}/files.rs`: reading an ignore file.
- `remote-agent/Cargo.toml` and `docs/architecture/ports-and-adapters.md`, only if a dependency is chosen.
- README.md's agent zone section, which says `.gitignore` isn't read.
