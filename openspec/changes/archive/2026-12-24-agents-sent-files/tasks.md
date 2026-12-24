# Tasks

This change starts once `agents-mcp-server` is merged and archived. Nothing here waits for the live check by itself, but its answers are in that change by then.

## 1. The shared contracts

- [x] 1.1 Compare the delta specs' MODIFIED requirements with the main specs after `agents-mcp-server`'s archive, and correct them where its live check changed them; verify `openspec validate agents-sent-files --strict` passes and each modified block differs from the main spec only where design.md says. (2026-12-23: compared with the main specs after the archive; nothing had to change)
- [x] 1.2 Add `SentCopy`, `Picture`, `NotKept`, `StoreName`, `SentId`, and the limits to `transcript/src/sent.rs`, and `image_size` for PNG, JPEG, GIF, and WebP headers, moved from the app's `model/attach.rs`, to `transcript/src/picture.rs`; verify with unit tests over real headers, cut headers, arbitrary bytes that never panic, store names with separators, dots, or a wrong length refused, and an entry without `copy` reading as no longer kept
- [x] 1.3 Add `store` to `AGENT_READ_ATTACHMENT`; verify with the new transcript `client-agent-sent-files`, the older fixtures unchanged, and the decoder in `remote-protocol/src/fuzz.rs`

## 2. Copying and serving

- [x] 2.1 Add what a copy becomes to `server/core/sent.rs`, and to `server/core/copies.rs` the room of a session and of the host, eviction, a send larger than the room, and which entry is copied next; give `looks.rs` one thread a session and the time for copying; verify with unit tests, including a replay's entries newest first and a newer send's copies never removed for an older one
- [x] 2.2 Copy in the worker that looks at files, from the open handle through a temporary name into the second store, within 30 s a call; verify with real-process tests in `remote-agent/tests/mcp/` for a normal send, an oversized file, a full store, a file that grows, eviction, and a session closed while copying
- [x] 2.3 Serve reads of the sent store, and remove copies on trim, clear, rewind, and session end; verify with real-process tests, one asserting that no session request names the sent store, one that a sweep removes a store that a killed core left, and one that another core's sweep leaves it
- [x] 2.4 Test a core restart and an upgrade with sent files; verify in `remote-agent/tests/upgrade.rs` that the entry appears once and its bytes read back
- [x] 2.5 Change the tool's description and its answer for an image that isn't a picture; verify with `server/mcp/protocol.rs`'s tests and a real-process test of an image over 50 MiB
- [x] 2.6 Update `process R8`'s bounds for the worker and the "Kept attachments" entry of `docs/code-map.md`; verify the entry names the second store, why it is separate, and when it goes
- [ ] 2.7 Run on Windows what only Windows can show of the copies: their access, a read-only copy removed and replaced, a copy that another program holds open, and the host's name in the marker; verify that `cargo test -p brindle-remote-agent --bin brindle-remote store`, `--bin brindle-remote sent_copies`, and `--test mcp` pass there (2026-12-23: type-checked only. PR #354's first Windows job stopped at `brindle`'s own tests, before this package's, so it is open until a green run there)

## 3. The zone's model

- [x] 3.1 Extend `src/agent/model/sent.rs`: the images in order, the view's state, moving, and what a new image or a dropped entry does; verify with unit tests for each scenario of "Moving between sent images"
- [x] 3.2 Add the thumbnail queue and its bounded cache to the model (`src/agent/model/pictures.rs`); verify with unit tests for visible rows first, the open image ahead, one read at a time, and eviction
- [x] 3.3 Make the image view and `ZoneSheet` exclude each other; verify with `model/sheet.rs`'s tests
- [x] 3.4 Add `src/agent/model/downloads.rs`: original or download, safe names and ` (2)`, the path for a file, and what a sweep removes; verify with unit tests for a changed length or time with and without a copy, a remote, every name rule on every platform, two names equal but for case, a keep time of 0, and the 1 GiB bound sparing the running download, and add it to `fcis`'s table and `PURE_MODULES`
- [x] 3.5 Add each file's showing state (downloading, failed) to the model, one download at a time and ahead of thumbnails; verify with unit tests for a second press, a retry, and a lost connection
- [x] 3.6 Name `image` in `Cargo.toml` at the lockfile's version, and decode and scale off the UI thread within limits (`src/agent/pictures.rs`); verify with unit tests over a cut PNG, a GIF's first frame, and a header claiming huge dimensions, and that `Cargo.lock` gains no package

## 4. Downloads

- [ ] 4.1 Add the seam `src/downloads.rs`: private directories, a temporary name then a rename, no execute permission, and the `Zone.Identifier` stream on Windows; add it to the `ports R4` table, `SEAMS`, and `ports R15`'s Band 6; verify with tests on both platforms for the permissions, a link in place of a directory, a file already there left alone, two writers at once, and the mark (2026-12-23: built, and its tests pass on Linux; in PR #354's first Windows job all of `agent::sent` and seven of the eight of `downloads::` passed, and `a_file_already_there_is_left_alone` failed, for which see 7.7, so it is open until a green run there)
- [x] 4.2 Sweep downloads when Brindle starts and once a day, on the background executor; verify with tests over a temporary sessions directory for an old session, a marker rewritten by a show, the size bound, and a file that can't be removed
- [x] 4.3 Read `BRINDLE_SESSIONS_DIR` once in `main` into `Settings`, and set it for every e2e case; verify with the harness's own test that no case writes under the real home

## 5. The components and the view

- [x] 5.1 Build the thumbnail tile in `ui/` on shadcn's Attachment (approved gap), with loading, shown, and failed states and its semantics (`design R9`); verify with component tests, its gallery page, and `ui/README.md`
- [x] 5.2 Build the image view in `ui/` on shadcn's Dialog and Carousel buttons (approved gap), with its keys, disabled ends, focus return, and semantics; verify with component tests and its gallery page in both themes
- [x] 5.3 Draw thumbnails in the sent entry and wire the view; verify with view tests in a GPUI test window for opening, the arrow keys, `<`, `>`, Escape during a turn, a press outside, a press from another zone, and a narrow zone
- [x] 5.4 Make a sent file's row on shadcn's Attachment a link for remotes too, with its progress, its failure, and a tooltip naming the path shown; verify with view tests, using a recording `BRINDLE_FOLDER_OPENER` program from `Settings`, for an unchanged original, a changed one, a remote's file, a failed read, a retry, and a closed zone leaving no finished file
- [x] 5.5 Add Show in Folder to the image view on shadcn's Button; verify with view tests that it takes the same path as a link, and still works when the copy is gone and the original isn't
- [x] 5.6 Add pictures, showing states, and the image view to the zone's dump, and the view's buttons to the pointer steps' names, and update `docs/reference/debug-hooks.md`; verify with the dump's unit tests

## 6. End to end and docs

- [x] 6.1 Add the e2e case `agent-sent-files`: the fake agent sends two images and a file, the view opens on a click, moves, and closes with Escape; verify it passes under `scripts/with-xvfb`
- [x] 6.2 Extend the remote e2e case: an image sent on a remote shows, and a file is downloaded whose bytes and name are checked at the recorded path; verify it passes in CI's remote job
- [x] 6.3 Document pictures, limits, where copies and downloads are kept and for how long, `~/.brindle/sessions` and `BRINDLE_SESSIONS_DIR`, snap programs and that hidden directory, and the two security risks of design.md in the README, and `src/downloads.rs` in `docs/code-map.md`; verify the keep-days key it names exists
- [x] 6.4 Add manual checks that Windows warns on opening a remote's download, and that a picture sent by a real Claude and a real Codex shows; verify they are in `docs/manual-checks/README.md`

## 7. After the review of 2026-12-23

- [x] 7.1 Read the thumbnails in view after a reload, after coming back from a subagent, and after each splice; verify with view tests through the scroller, and one that a read the link refused isn't tried again by a splice
- [x] 7.2 Hold back the image view's keys for half a second once a request closed it, and let a picture open while a request waits; verify with a window test of every key that asserts that no call at all was made, and with model tests of the bound on both sides and of a request that comes after
- [x] 7.3 Add `agent_open_sent_image`, `Open Sent Image`; verify with a window test and a palette test
- [x] 7.4 Count a lossless WebP's code tables; verify with a unit test over data full of them, in a still picture, an animated one, and a lossy one's transparency
- [x] 7.5 Say a picture's whole name, path, and remote in its tooltip; verify with model, component, and view tests
- [x] 7.6 Wait for the decoder's turn without a thread; verify with a test that an image stepped past leaves the line
- [x] 7.7 Take the Win32 code out of a failed rename's `HRESULT`, so that a download that is already there is found on Windows; verify with a unit test in `remote-protocol/src/win.rs` and type-checking for Windows (`a_file_already_there_is_left_alone` failed there in CI)
