# Tasks

## 1. Shared contracts

- [x] 1.1 `remote-protocol/src/client.rs`: `AGENT_FIND_FILES` (65, `AgentFindFiles { req, session, query }`), `AGENT_FILES` (46, `AgentFiles { req, session, query, paths, partial? }`), `Welcome.find_files` (omitted when false), `MAX_FIND_QUERY`, `MAX_FOUND`, `MAX_FOUND_PATH` and the frame-bound assertion; the module docs' table and protocol 4 notes; samples, roundtrips, documented field names, unknown and missing fields, wrong direction. Verify: `cargo test -p brindle-remote-protocol`.
  Done: both messages, the `WELCOME` field and the bounds, with a field-name test and a test that the largest answer fits one frame; 155 lib tests pass.
- [x] 1.2 Fuzz both decoders (`fuzz.rs`) and add the transcripts `client-agent-find-files` and `client-agent-find-files-refused` (design decision 10), no existing fixture changed. Verify: `cargo test -p brindle-remote-protocol --test transcripts` and the fuzz tests.
  Done: fuzz cases for both messages and `WELCOME.find_files`; three new fixtures (a third, `client-agent-find-files-old-client`, pins protocol 3's refusal); no existing fixture changed.

## 2. The search (pure) and its platform seam

- [x] 2.1 `remote-agent/src/server/core/files.rs` (whole pure module, added to fcis's table and `PURE_MODULES`): the query's parsing and its refusals, `rank`, the skipped directories, hidden entries, links, the breadth-first walk over a directory reader and a clock probe passed in, every bound with `partial`, an unreadable root. Verify: its unit tests (design decision 14) and `cargo test -p brindle --test architecture`.
  Done: `Query`, `rank`, `search` and the bounds, 13 unit tests over a tree in memory; in `PURE_MODULES` and fcis's table.
- [x] 2.2 `server/platform/{unix,windows}/files.rs`: one directory's entries as the neutral `Found` (`platform/mod.rs`): name, kind (a file, a directory, a link to a file, anything else) and hidden (Windows: the hidden attribute too), links not followed, names that aren't UTF-8 skipped. Verify: a unit test on a temporary directory with a file, a directory, a link to each and a hidden file (Linux here; the Windows one on CI).
  Done: the neutral type is `DirEntry` with `EntryKind` (`Found` was taken by the attachment store); Windows counts every reparse point as a link; a test on each platform, the Windows one (hidden attribute, a junction) for CI.

## 3. The core

- [x] 3.1 `process R8`'s exception in `docs/architecture/process-architecture.md` (design decision 2), and the `Waker::wake` allowances dropped on both platforms. Verify: the doc reads as the design says; `cargo clippy` clean.
  Done: R8 states the exception and when it ends, the anti-pattern names it; both `wake()` allowances gone; clippy clean.
- [x] 3.2 `server/core/finder.rs`: the searches in flight (at most `MAX_SEARCHES`), one worker thread each under `catch_unwind`, answers on a channel and the loop's `Waker`, drained each turn into `AGENT_FILES` or `ERROR` for a client still connected; the gate (`AgentRequest::FindFiles`), the attached and agent-session checks, `WELCOME.find_files` on protocol 4. Verify: unit tests of the pure parts in `policy.rs`; a real-role test in `remote-agent/tests/` with the fake ACP agent: a search ranked with hidden, skipped and linked-directory entries left out, a client without the session attached refused, a terminal session refused, `WELCOME` offering it on protocol 4 only.
  Done: `finder.rs`, drained each turn in `Core::turn`; the gate and `offers_file_search` tested in `policy.rs`; two real-role tests in `remote-agent/tests/agents.rs` (the search and its refusals, and a search never leaving its directory). The four-at-once refusal has a third, `a_fifth_file_search_at_once_is_refused_until_one_ends`, which holds four searches with the debug-only fault switch `BRINDLE_TEST_SEARCH_GATE` (`fault.rs`, waited on in `finder.rs`'s `hold_at_gate`) rather than a slow directory.

## 4. The client

- [x] 4.1 `src/remote/local/connection.rs`: `Negotiated` keeps `find_files`; `Running::find_files(query)` (`Carry::Never`, `NotSent::NotOffered` when the link doesn't offer it); `AGENT_FILES` routed to the session's sink (`SessionSink::files`); the request id kept; `endpoint_env.rs`, `session.rs` and `remote/mod.rs` follow. Verify: connection unit tests: not offered, offered and answered, the answer routed.
  Done: `Negotiated { protocol, find_files }` from the `WELCOME`; a search while the link is down is `NotSent::LinkDown` (the design's "or the last one" reads as down, never sent); two connection tests.
- [x] 4.2 `src/agent/mentions.rs` (whole pure module): `word(text, cursor)` and `remove(text, range)`. Verify: unit tests (design decision 14) and the architecture test.
  Done: four unit tests; in `PURE_MODULES` and fcis's table.
- [x] 4.3 `src/agent/model/mention.rs` (whole pure module) and `commands.rs`/`model/options.rs`: `Asking`, `Stage::Files`, `Pick::File`, the rows filtered while waiting, the keys, a choice attaching `Draft::link` and removing the word, the ninth refused, `NotOffered` and refusals silent, the dump's `--- completion files` line. Verify: model unit tests, including the dump line.
  Done: `Mentions` (asking, due, asked, answer, dismissed) and `Stage::Files { partial }`; a refused file is `KeyOutcome::Refused`; an answer dropped while no mention shows lets its query be asked again; seven model tests.
- [x] 4.4 The shell: `src/agent/mod.rs` sends the searches the model asks for and applies a choice; `sink.rs` hands `AGENT_FILES` to the model (`AgentEvent::Files`); the view's rows come from the completion as the slash list's do. Verify: the sink's unit test; `cargo build`; `cargo clippy --locked --workspace --all-targets -- -D warnings`.
  Done: `Agent::search_due` after typing, keys and answers; a search's failed reply logged at debug and shown nowhere; the sink's test and a zone test over the real sink; clippy clean. The view needed no change.

## 5. End to end and docs

- [x] 5.1 E2E case `agent-file-mention` (design decision 14) with the fake ACP agent, and `windows-agent-file-mention` in `cases/win.rs`. Verify: `scripts/with-xvfb env BRINDLE_E2E=1 cargo test --test e2e -- agent-file-mention` passes; the Windows case is written for CI's `windows-e2e`.
  Done: `attach::mention`, registered under both names (the same function; its link check reads only the URI's end); passes under `scripts/with-xvfb`.
- [x] 5.2 CLAUDE.md's dump paragraph (`--- completion files …`) and its manual checks (a press on a file row; the list over SSH and in a container with a real agent), `docs/code-map.md`'s server, client and agent entries, README.md's agent zone section. Verify: each names what was built.
  Done: the dump paragraph, the Windows e2e list and a manual check in CLAUDE.md; code-map's file searches, protocol 4, client and file mentions entries; README's attachment list.
- [x] 5.3 The proposal-only follow-up `agents-file-mentions-ignore-files` (design decision 4). Verify: `openspec validate agents-file-mentions-ignore-files` passes.
  Done: its proposal, with six open questions. `openspec validate` refuses it for having no deltas, as it refuses every proposal-only change (`agents-option-defaults` the same), so the Verify was checked as "it parses and says only that".
- [x] 5.4 The whole workspace: `cargo test --workspace --locked`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, the agent e2e cases under `scripts/with-xvfb`, and `openspec validate agents-file-mentions --strict`. Verify: all pass, with the known flakes rerun once.
  Done: 3320 passed, 0 failed, 4 ignored (baseline 3285), after relay.rs's known flake `a_login_shell_that_takes_too_long_is_ended_and_reported` failed once and passed on its rerun; clippy clean; the agent e2e cases with `BRINDLE_E2E_SLOW=2` 92 passed, 3 skipped (`remote-agent-*`, the static musl fake agent not built); valid.
