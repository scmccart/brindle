# Tasks

## 1. The matcher (pure)

- [x] 1.1 Add `remote-agent/src/server/core/ignore.rs` (design decisions 1 and 4): `Case::{Exact, Folded}` and `Case::of(PathStyle)`, `Patterns::parse(bytes, case) -> Result<Patterns, Skipped>` with the line rules (comments, escapes, trailing spaces and `\r`, the byte-order mark, `!`, a trailing `/`, anchoring) and the bounds `IGNORE_FILE_BYTES`, `IGNORE_FILE_PATTERNS`, `IGNORE_LINE_BYTES`, the token NFA (`*`, `?`, classes with ranges, negation, escapes and POSIX names, `**/`, `/**/`, `/**`), and `Patterns::verdict(path, dir) -> Option<Verdict>`, last matching rule first. Unit tests in the same file: a table of patterns, paths and git 2.53's answers (design, Context), invalid patterns never matching, each bound, folded case, a pathological `*a*a*a…` pattern answering at once, and every byte value and truncated escape or class parsed without a panic. Verify with `cargo test -p brindle-remote-agent --locked server::core::ignore`.
- [x] 1.2 Register the module: `mod ignore;` in `server/core.rs`, `ignore.rs` in `tests/architecture.rs`'s `PURE_MODULES` and in `docs/architecture/functional-core-imperative-shell.md`'s "Whole pure modules" table. Verify with `cargo test -p brindle --locked --test architecture`.

## 2. The walk (pure)

- [x] 2.1 Change `files::search` to take a `Case` and a `Tree` (`entries`, `bytes(Place, limit)`, `above(up) -> Option<Above>`, `out_of_time`), keep the scope chain per queued directory (`Rc<Scope>`), find the repository's root in the listing or up to `ABOVE` (32) levels, read `.gitignore` (in a repository), `.ignore` and `info/exclude` per design decision 2, apply decision 3's precedence after `SKIPPED` and the hidden rule, pass over an ignore file past a bound or `IGNORE_PATTERNS`, and check the clock before each entry (design decision 4). Update `files.rs`'s module doc and the existing tests to the trait. New unit tests over the in-memory tree: `dist/` and `*.log` left out, a negation in a subdirectory, an ignored directory not descended and its negated file not brought back, `.ignore` over `.gitignore`, no `.gitignore` outside a repository but `.ignore` read, a nested repository starting afresh, the repository's root above the session's directory with anchored and unanchored patterns, `info/exclude` read only for a `.git` directory, the 32-level limit, a file past each bound passed over, an unreadable ignore file passed over, folded case, a `.`-query not bringing back an ignored file, and the per-entry clock stopping a large directory with `partial`. Verify with `cargo test -p brindle-remote-agent --locked server::core::files`.

## 3. The shell

- [x] 3.1 In `server/core/finder.rs`, implement `files::Tree` for the search's reader (`Disk`): `entries` through `platform::files::read_dir`, `bytes` reading only a regular file (`symlink_metadata`) at most `limit + 1` bytes, `above` through `Path::ancestors` and the `.git` probe, and `out_of_time` against the deadline; pass `Case::of(platform::PATH_STYLE)`. Unit tests in the same file over a temporary directory: a regular file read, a file past the limit cut at the limit plus one, a symbolic link to a file refused (Unix), and `above`'s names and `.git` kinds. Verify with `cargo test -p brindle-remote-agent --locked server::core::finder`.
- [x] 3.2 Real-role test in `remote-agent/tests/agents.rs` (fake ACP agent): a session in a repository's subdirectory, with a root `.gitignore` (`*.gen.rs`, `dist/`), a subdirectory `.gitignore` taking a pattern back, an `.ignore`, `info/exclude`, a nested repository, and a `.gitignore` larger than 256 KiB in another directory, searched through the core, the answer holding exactly the files git and `rg` would list and no path outside the session's directory. Verify with `cargo test -p brindle-remote-agent --locked --test agents file_search`.

## 4. Documentation

- [x] 4.1 README.md's agent zone section (ignore files honoured, which ones, Attach File for an ignored file) and `docs/code-map.md`'s file-search entry (`ignore.rs`, the `Tree` trait, the scope chain, the bounds). Verify by reading them against design decisions 2 to 4.

## 5. Checks

- [x] 5.1 `cargo build --locked`, `cargo test --workspace --locked`, `cargo clippy --locked --workspace --all-targets -- -D warnings` and `cargo test -p brindle --locked --test architecture` pass, and `Cargo.lock` is unchanged.
- [x] 5.2 The file-mention view test on a real core, which replaced the `agent-file-mention` e2e cases (`e2e-move-down`), passes: `cargo test -p brindle --locked an_at_word_lists_the_sessions_files`, and the e2e suite's remaining agent cases still pass headless (`systemd-run --user --scope --quiet scripts/with-xvfb env BRINDLE_E2E=1 cargo test --locked --test e2e -- agent-`). The Windows job runs the view test and task 3.2's real-role test on Windows, with folded case.

## 6. Architecture review fixes

- [x] 6.1 Bound one entry's matching by counted work (design decision 4): `ignore::Steps`, `IGNORE_MATCH_STEPS`, `OutOfSteps` from `Patterns::verdict`, `Scope::ignores` listing an entry past it; `verdict` folds the path itself. Tests: a hostile pattern set against a long name in `ignore.rs` and through the walk in `files.rs`, no timing assert.
- [x] 6.2 Check the clock before each ignore file read and each level looked at above (decision 4), with a test over the in-memory tree; `.ignore` above the session's directory worded as the design reads it (decision 2) in the agent-zones spec and README, with a test.
- [x] 6.3 Nits: `platform::files::open_regular` (no link, no waiting on a FIFO) and a linked `.git/info` refused in `finder.rs`; `[[:` read as git's wildmatch reads it; a `..` in the session's directory documented (decision 5).

## Workflow follow-up

- Archive after review, syncing the two delta specs.
