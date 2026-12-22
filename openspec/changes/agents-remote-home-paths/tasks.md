# Tasks

Before starting:
- Land this before `agents-resume-asks-directory` (it lists by directory) and `agents-breadcrumb-menus` (it changes the same breadcrumb).
- `agents-sent-files` and `agents-mcp-server` may also add a `WELCOME` field: merge main first and keep every field's transcript.
- Never run `cargo fmt`.

## 1. Shared contracts

- [x] 1.1 Add `Welcome.home: Option<String>` (`remote-protocol/src/client.rs`, `default`, omitted when `None`) and its line in the module's protocol 4 notes (decision 2). Verify with a new transcript `client-welcome-home`, every existing `WELCOME` transcript unchanged byte for byte, a decode test with the field absent, and a fuzz seed with it.

## 2. Pure code

- [x] 2.1 Write the failing test first: a zone in `~/src/garden` with a conversation in `/home/u/src/garden` asks git about the latter. Then add `git_dir` (`src/agent/model/git.rs`, decision 1). Verify with a table test over decision 1's rows for POSIX and Windows styles.
- [x] 2.2 Add `HostHome` with its parsing constructor. Verify with unit tests: absolute POSIX and Windows paths kept in normal form; relative, empty, and over-long ones refused.
- [x] 2.3 Add `expand` beside `shown` (`src/directory_palette.rs`) as inverses (decision 4). Verify with unit tests: `~`, `~/a`, `/home/u`, `/home/user2`, a trailing separator, and `C:\Users\u` in another case.
- [x] 2.4 Give `DirectoryModel` the host's home, settable while open: rows shown with `~`, recents deduplicated by expanded path, `Folder` and typed rows confirming as written, Tab completing to the `~` form, and the highlight kept by directory (decisions 4 and 5). Verify with unit tests for each, and a typed `~/src/api` confirming as typed, the home known or not.
- [x] 2.5 Make `conversations::shown_dir`, `list_dir`, `lister_plan`, and `open_plan`'s callers compare and show with the host's home. Verify with unit tests: a zone in `~/src` and a list for `/home/u/src` on one remote are the same directory.

## 3. Helper and client

- [x] 3.1 Fill `Welcome.home` in `core/clients.rs` on protocol 4 connections, gated in `policy.rs` (decision 2). Verify with the core's unit tests for protocols 3 and 4 and no home, and a real-process test in `remote-agent/tests/` that `WELCOME` carries the test's `HOME`.
- [x] 3.2 Keep it in `Negotiated`, forward `home()` through `session.rs` and `src/server/mod.rs`, and remember the last per endpoint in memory (decision 3). Verify with client tests against the fake core: said, not said, and a relative path giving `None` on a working connection.

## 4. App

- [x] 4.1 Use `git_dir` in `git_trigger` and `git_follow_dir`, and call the latter when the home arrives. Verify with a GPUI window test on the fake agents: a zone started in `~/src/garden` sends no `GIT_STATUS` before its conversation, then one for the full path, and takes a pushed state for it.
- [x] 4.2 Bring the home back with the palette's lookup and give it to the open model (`src/workspace/directory.rs`). Verify with a `Workspace` window test: the palette opens before the host answers, then its row changes to `~/…`, still highlighted.
- [x] 4.3 Show a remote's directories with `~` in the breadcrumb (`Breadcrumb` and its `Tooltip`, the full path in the latter), the conversations palette's title, and the reasons. Verify with view tests of `crumb_root_of` and the palette's title for local, remote with home, and remote without.

## 5. Docs and checks

- [x] 5.1 Update `README.md`'s directory palette text and `docs/code-map.md`'s protocol, client, and directory entries.
- [x] 5.2 Run `cargo test --workspace`, clippy as CI does, and the existing e2e cases for the directory palette and git state. No new e2e case: the window and real-process tests cover it.
- [x] 5.4 After review: keep a remote's directory as written wherever an agent starts or it is saved (decision 4), keep the highlighted row and what enter does when the home is learned (decision 5), keep one home per endpoint (decision 3), and refuse a home with a control character (decision 2). Verify with window tests for a host whose stated home isn't the agent's `HOME`, a remembered home gone stale, and the home learned under each kind of typed text with enter pressed right after.
- [x] 5.5 Highlight a typed directory's own row after each change of the text (decision 8). Verify with window tests, on this machine and a remote, for `~` and full paths, a trailing separator, a path not answered, found, and not there, the home learned meanwhile, the highlight moved before and after, and a plain word unchanged.
- [x] 5.6 Continue a listed conversation in its lister's full directory (decision 4). Verify with a window test: a zone in `~/src` whose conversation is in `/data/u/src` lists, and the choice continues there in a new tab and in a stopped zone.
- [ ] 5.3 Manual, by the user (on `docs/manual-checks/README.md`): on A8, pick `~/src/garden` from the list and check that the branch shows and the breadcrumb reads `A8:~/src/garden`.
