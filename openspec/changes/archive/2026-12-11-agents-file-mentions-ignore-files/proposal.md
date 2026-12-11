# Proposal

**Depends on:** `agents-file-mentions` (the terminal server's file search for an `@` word, and its pure walk in `server/core/files.rs`), implemented and archived.
**Next:** nothing depends on it.

## Why

An `@` word in an agent zone's prompt lists the files in the session's directory. The search leaves out hidden entries and a fixed list of directories (`.git`, `.hg`, `.svn`, `.jj`, `node_modules`, `target`, `__pycache__`), but reads no `.gitignore`. In a project whose build output, vendored code or generated files live elsewhere (`dist/`, `build/`, `vendor/`, `out/`, a `.venv`), those files fill the list and use up the search's bounds (50,000 entries, 250 ms), so the files a user means can be missing from a `partial` answer. The user's tools already say what isn't part of the project: `.gitignore`, `.ignore` and the repository's `info/exclude`.

## What Changes

- The terminal server's file search leaves out what the project's ignore files leave out, as `git` and `rg` would, so the list shows the project's own files first and the bounds are spent on them:
  - `.gitignore` in every directory of a git repository, from the repository's root (found at most 32 directories above the session's directory) down, with a repository nested inside starting afresh, and the repository's `.git/info/exclude`;
  - `.ignore` in every directory, inside a repository or not, which wins over `.gitignore` as it does for `rg`;
  - gitignore's patterns in full: anchoring, `*`, `?`, `**`, character classes, negation with `!`, a trailing `/`, escapes and trailing spaces; without regard to case on a Windows host.
- An ignore file that is too large (over 256 KiB, 4,096 patterns, or a line over 1,024 bytes) or is a symbolic link is passed over, so a bound shows more files, never fewer. Reading ignore files is inside the search's existing time bound.
- The fixed list of skipped directories stays. There is no way to turn ignore files off for one search: Attach File still takes any path.
- Nothing changes on the wire, in Brindle or in the zone's keys; the search's existing bounds are unchanged.

The proposal's open questions are answered in design.md (decisions 1 to 8), each decided by the implementer and flagged; the matcher is written in this repository rather than taken from the `ignore` crate (decision 1).

## What the full changes already say

- `agents-file-mentions`, design decision 3: what a search lists, and the fixed list of directories never descended. Decision 4: ignore files not honoured, and why (no small faithful parser, no new dependency). Decision 2: the search's bounds.
- `agent-zones`' "Which files a mention lists" (added by `agents-file-mentions`): the requirement this change modifies.

## Capabilities

### New Capabilities
- None.

### Modified Capabilities
- `agent-zones`: which files a mention lists (ignore files honoured).
- `agent-sessions`: a file search's reads of ignore files and their bounds (a new requirement beside "File searches are bounded", whose bounds are unchanged).

## Impact

- `remote-agent/src/server/core/ignore.rs` (new, pure): gitignore's patterns, one ignore file's rules and their bounds.
- `remote-agent/src/server/core/files.rs`: the walk reads ignore files through the reader it is given and leaves out what they ignore; its reader becomes a trait (`Tree`).
- `remote-agent/src/server/core/finder.rs`: the reader's reads of ignore files and of the directories above the session's directory (`std::fs`, regular files only).
- `tests/architecture.rs` (`PURE_MODULES`) and `docs/architecture/functional-core-imperative-shell.md`'s table gain `ignore.rs`.
- `remote-agent/tests/agents.rs`: a real-role search of a repository with ignore files.
- README.md's agent zone section, `docs/code-map.md`'s file-search entry.
- No dependency (`remote-agent/Cargo.toml`, `Cargo.lock` and `ports R3` unchanged), no wire change.
