# Tasks

## 1. The shape of a send, and the shared contracts

- [ ] 1.1 Add a `send-user-file` scenario to `scripts/capture-air.py` (Remote Control on, two images and a text file, one call by a subagent, then a `session/load`), have the brindle-windows session run it, and commit the sanitized fixtures; verify they show the tool's name, input, statuses, and result, and correct design decision 2 if they differ
- [ ] 1.2 Add `transcript/src/sent.rs`: `SentFile`, `SentBody`, `NotKept`, `Original`, `StoreName`, the limits, and `image_size` for PNG, JPEG, GIF, and WebP headers; verify with unit tests over real headers, cut headers, arbitrary bytes that never panic, and store names with separators, dots, or a wrong length refused
- [ ] 1.3 Add `Entry::Sent` to the transcript's events, fold, bounds, and Markdown export; verify with `transcript/tests/events.rs` and the fold's unit tests
- [ ] 1.4 Add `store` to `AGENT_READ_ATTACHMENT`; verify with the new transcript `client-agent-sent-files`, the older fixtures unchanged, and the decoder in `remote-protocol/src/fuzz.rs`

## 2. The server's decisions

- [ ] 2.1 Read the tool's name, paths, and caption in `acp/v1/decode.rs` into a `SendRequest` form, before the raw input is cut; verify with unit tests over task 1.1's fixtures, an `mcp__` name, and malformed input
- [ ] 2.2 Add `acp/reduce/sent.rs`: hold the request until its call completes, ask for the copies, and add the entry to the call's conversation; verify with reducer tests for a failed call, a subagent's call, a replayed call, more than 20 files, and a ninth waiting send
- [ ] 2.3 Checkpoint the held requests and the sent store; verify with checkpoint round-trip tests and a restart between completion and copy
- [ ] 2.4 Add the pure part of `server/core/sent.rs`: path resolution, refused paths for both platforms, eviction order, and what a copy becomes; verify with unit tests, including UNC, `\\?\`, device, and drive-relative paths on every platform
- [ ] 2.5 Add the new whole pure modules to `fcis`'s table and `PURE_MODULES`; verify with `cargo test -p brindle --test architecture`

## 3. Copying and serving

- [ ] 3.1 Add a `resolve_file` item to `server/platform/{unix,windows}/files.rs` that follows links to a real path; verify with unit tests on both platforms for links, dangling links, FIFOs, junctions, and directories
- [ ] 3.2 Add the copy worker on the shared places, one send at a time per session, writing through a temporary name into the second store and recording each original's path, length, and modification time from the open handle; verify with real-process tests in `remote-agent/tests/agents/` for a normal send, a missing file, an oversized file, eviction, and a session closed while copying
- [ ] 3.3 Serve reads of the sent store, and remove copies on trim, clear, and session end by the keep days; verify with real-process tests, one asserting that no `session/new` names the sent store
- [ ] 3.4 Extend `brindle-fake-acp-agent` with a script line that reports a `SendUserFile` call; verify with its parser's tests, and document it in `docs/reference/e2e.md`
- [ ] 3.5 Test a core restart and an upgrade with sent files; verify in `remote-agent/tests/upgrade.rs` that the entry appears once and its bytes read back
- [ ] 3.6 Update the "Kept attachments" entry of `docs/code-map.md`; verify it names the second store and why it is separate

## 4. The zone's model

- [ ] 4.1 Add `src/agent/model/sent.rs`: the images in order, the view's state, moving, and what a new image or a dropped entry does; verify with unit tests for each scenario of "Moving between sent images"
- [ ] 4.2 Add the thumbnail queue and its bounded cache to the model; verify with unit tests for visible rows first, the open image ahead, one read at a time, and eviction
- [ ] 4.3 Make the image view and `ZoneSheet` exclude each other; verify with `model/sheet.rs`'s tests
- [ ] 4.4 Add `src/agent/model/downloads.rs`: original or download, safe names and ` (2)`, the path for a file, and what a sweep removes; verify with unit tests for a changed length or time, a remote, every name rule on every platform, two names equal but for case, a keep time of 0, and the 1 GiB bound sparing the running download
- [ ] 4.5 Add each file's showing state (downloading, failed) to the model, one download at a time and ahead of thumbnails; verify with unit tests for a second press, a retry, and a lost connection
- [ ] 4.6 Name `image` in `Cargo.toml` at the lockfile's version, and decode and scale off the UI thread within limits; verify with unit tests over a cut PNG, a GIF's first frame, and a header claiming huge dimensions, and that `Cargo.lock` gains no package

## 5. Downloads and the file manager

- [ ] 5.1 Add the seam `src/downloads.rs`: private directories, a temporary name then a rename, no execute permission, and the `Zone.Identifier` stream on Windows; add it to the `ports R4` table and `SEAMS`; verify with tests on both platforms for the permissions, a link in place of a directory, a file already there left alone, two writers at once, and the mark
- [ ] 5.2 Sweep downloads when Brindle starts and once a day, on the background executor; verify with tests over a temporary sessions directory for an old session, a marker rewritten by a show, the size bound, and a file that can't be removed
- [ ] 5.3 Add `links::show_in_folder`: gpui's `reveal_path` on Linux, the existing Explorer call on Windows, and the program `BRINDLE_FOLDER_OPENER` names; verify with unit tests that the program gets the path as its one argument, a missing file is an error, a network path is refused, and `BRINDLE_LINK_OPENER` is never used

## 6. The components and the view

- [ ] 6.1 Build the thumbnail tile in `ui/` on shadcn's Attachment (approved gap), with loading, shown, and failed states; verify with component tests, its gallery page, and `ui/README.md`
- [ ] 6.2 Build the image view in `ui/` on shadcn's Dialog and Carousel buttons (approved gap), with its keys, disabled ends, and focus return; verify with component tests and its gallery page in both themes
- [ ] 6.3 Draw the sent entry in the conversation and wire the view; verify with view tests in a GPUI test window for opening, the arrow keys, `<`, `>`, Escape during a turn, a press outside, and a narrow zone
- [ ] 6.4 Draw a sent file's link on shadcn's Attachment, with its progress, its failure, and a tooltip naming the path shown; verify with view tests, using a recording `BRINDLE_FOLDER_OPENER` program from `Settings`, for an unchanged original, a changed one, a remote's file, a failed read, a retry, and a closed zone leaving no finished file
- [ ] 6.5 Add Show in Folder to the image view on shadcn's Button; verify with view tests that it takes the same path as a link, and still works when the copy is gone and the original isn't
- [ ] 6.6 Add sent files, their showing state, and the image view to the zone's dump, and update `docs/reference/debug-hooks.md`; verify with the dump's unit tests

## 7. End to end and docs

- [ ] 7.1 Add the e2e case `agent-sent-files`: the fake agent sends two images and a file, the view opens on a click, moves, and closes with Escape, and the file's link gives its path to a recording `BRINDLE_FOLDER_OPENER`; verify it passes under `scripts/with-xvfb`
- [ ] 7.2 Add a remote e2e case that shows an image sent on a remote, and downloads a file whose bytes and name are checked at the recorded path; verify it passes in CI's remote job
- [ ] 7.3 Document sent files, their limits, where copies and downloads are kept and for how long, `BRINDLE_FOLDER_OPENER`, `~/.brindle/sessions` and `BRINDLE_SESSIONS_DIR`, snap programs and that hidden directory, and reloading in the README, and `src/downloads.rs` in `docs/code-map.md`; verify the keep-days key it names exists
- [ ] 7.4 Add manual checks that a link selects the file and brings the file manager to the front on GNOME (Wayland) and Windows, that Windows warns on opening a remote's download, and for a real Claude send with Remote Control on, where the files still reach the phone; verify they are in `docs/manual-checks/README.md`
