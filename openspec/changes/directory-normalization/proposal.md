# Proposal

**Depends on:** nothing.
**Coordinates with:** `agents-session-list` (archived; its filter on a listing's directories, flag 9), `agents-directory-picker` (archived; a chosen directory and `cwd_required`), and the recent directories list.
**Next:** nothing depends on it.

**Status: proposal stage (2026-12-08).** It came from `agents-air-extensions`' real Claude run on Windows (that change's design, "A real Claude zone on Windows"). It has no design, specs or tasks yet.

## Why

Brindle compares and passes on directories as the person wrote them. On Windows, `brindle agent -d C:/tmp/air7/proj` started Claude, and its conversation list read "no earlier conversation in C:/tmp/air7/proj". Claude's `session/list` did return that directory's conversations, under `C:\tmp\air7\proj`. With `-d C:\tmp\air7\proj` the same run found them.

The server keeps only the conversations whose directory is the zone's (`remote-agent/src/acp/reduce/list.rs`, `same_dir`). It drops a trailing separator and compares the rest byte for byte, so `C:/x` and `C:\x` differ, and so do `c:\x` and `C:\X`, which Windows treats as one directory. The app makes the same comparison when it picks the zone that lists for a pane (`src/agent/conversations.rs`, `same_dir`, "as the server's filter compares them"). The recent directories list already folds case and separators on Windows (`src/recent_dirs.rs`, `same`). So the three disagree, and the agent gets whatever spelling came in, which it may record in that form for the next list.

## What Changes (to design)

- **One normal form, set where a directory comes in.** `-d`, a profile's `cwd`, the directory picker, a split's or a terminal's reported directory, and a continued conversation's directory become one normal form for the host's `PathStyle` before Brindle uses them. On Windows: `\` separators, an upper-case drive letter, no trailing separator except at a drive's root, `.` and `..` resolved lexically, and no `\\?\` prefix. On Unix: no trailing separator except `/`, and `.` and `..` resolved lexically. Nothing reads the file system to do this, so a remote host's path works the same, and symbolic links stay as written.
- **One comparison, shared.** A pure function in `brindle-term-core` beside `PathStyle` (which both sides already use) says whether two directories are one in a style: equal normal forms, and on Windows equal without case. The server's list filter, the app's lister choice, and the recent directories list call it in place of their own.
- **What the agent is given.** `session/new`, `session/load`, `session/resume`, and `session/list` carry the normal form, so a later list matches whatever spelling the person typed.
- **What's shown stays readable.** A zone, the choosing screen, and the recent list show the normal form, `~` kept where Brindle shows it today.

## Open questions

- Whether the server normalizes as well as the app (a protocol 4 client from an older build sends a directory as typed), or only compares through the shared function.
- Whether `..` is resolved lexically, or left alone because `a/link/..` isn't `a` when `link` is a symbolic link. Resolving it in the file system would read a remote host's disk.
- Whether a conversation an agent recorded under another spelling (an existing `C:/x` one) is matched by the comparison alone, with no migration.
- Whether a Windows UNC path (`\\server\share\x`) and a mapped drive naming the same place stay apart (recommended: they do; only spelling is folded).
- Which tests: unit tests of the normal form and the comparison for both styles, the list filter with mixed spellings, and a Windows e2e case continuing with `-d C:/…`.

## Impact

`brindle-term-core` gains the normal form and the comparison, unit-tested. The app's directory inputs, `agent/conversations.rs`, and `recent_dirs.rs`, and the helper's `acp/reduce/list.rs`, use them. No wire change is expected. The `agent-sessions`, `agent-zones`, and `configuration` specs gain scenarios for a directory written with other separators or another case.
